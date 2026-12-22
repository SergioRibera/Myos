//! Rows ↔ sync payloads, driven by [`crate::spec`].
//!
//! Values travel as their `SQLite` storage class: INTEGER as a zig-zag varint,
//! TEXT as UTF-8, BLOB raw; NULL is an absent tag. Tables are STRICT, so the
//! declared type of a column is its storage class. An absent tag on a
//! `NOT NULL DEFAULT` column means the default (older senders do not know the
//! column).

use std::collections::HashMap;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params_from_iter};
use uuid::Uuid;

use crate::Error;
use crate::spec::{Members, TAG_DELETED_AT, TAG_FIELD_HLC, TAG_MEMBERS, TableSpec};
use crate::tlv::{Tlv, TlvError};

/// Size limit of one payload.
pub(crate) const PAYLOAD_LIMIT: usize = 1024 * 1024;

/// Storage class of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Integer,
    Text,
    Blob,
}

/// What a payload decoder needs to know about a column.
#[derive(Debug, Clone)]
struct Column {
    class: Class,
    /// Value for an absent tag.
    default: Value,
    /// Value the column holds in a tombstone: NULL when nullable, else the
    /// declared default, else a placeholder that says nothing about the
    /// deleted row.
    scrubbed: Value,
}

/// Placeholder of a `NOT NULL` column without a default in a tombstone. It
/// satisfies the column's checks (lengths, lower bounds) and carries no
/// information.
fn placeholder(table: &str, name: &str, class: Class) -> Value {
    match (table, name, class) {
        ("routine_share", "token_hash", _) => Value::Blob(vec![0; 32]),
        (_, "grams_mg" | "yield_mg", _)
        | ("routine_version" | "nutrition_plan_version", "n", _) => Value::Integer(1),
        (_, _, Class::Integer) => Value::Integer(0),
        (_, _, Class::Text) => Value::Text("-".to_owned()),
        (_, _, Class::Blob) => Value::Blob(vec![0; 16]),
    }
}

/// Nullable columns a table-level check needs set in a tombstone.
fn required_in_tombstone(table: &str, name: &str) -> bool {
    // `meal_item`: a catalog-style source needs a food id.
    matches!((table, name), ("meal_item", "food_id"))
}

/// Columns of one table.
#[derive(Debug, Clone, Default)]
pub(crate) struct Columns(HashMap<String, Column>);

impl Columns {
    /// Read `table`'s declared columns.
    pub(crate) fn of(conn: &Connection, table: &str) -> Result<Self, Error> {
        let mut statement = conn.prepare_cached(
            "SELECT name, type, dflt_value, \"notnull\" FROM pragma_table_info(?1)",
        )?;
        let rows = statement.query_map([table], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })?;
        let mut columns = HashMap::new();
        for row in rows {
            let (name, declared, default, not_null) = row?;
            let class = match declared.to_ascii_uppercase().as_str() {
                "INTEGER" => Class::Integer,
                "TEXT" => Class::Text,
                "BLOB" => Class::Blob,
                _ => return Err(Error::OutOfRange("column type")),
            };
            // Defaults in our schema are integer literals.
            let default = default
                .and_then(|literal| literal.parse::<i64>().ok())
                .map_or(Value::Null, Value::Integer);
            let scrubbed = match (not_null || required_in_tombstone(table, &name), &default) {
                (false, _) => Value::Null,
                (true, Value::Null) => placeholder(table, &name, class),
                (true, default) => default.clone(),
            };
            columns.insert(
                name,
                Column {
                    class,
                    default,
                    scrubbed,
                },
            );
        }
        Ok(Self(columns))
    }

    fn get(&self, name: &str) -> Result<&Column, Error> {
        self.0.get(name).ok_or(Error::OutOfRange("column"))
    }

    /// Tombstone values of `spec`'s data columns, in spec order.
    pub(crate) fn scrubbed(&self, spec: &TableSpec) -> Result<Vec<Value>, Error> {
        spec.columns
            .iter()
            .map(|name| Ok(self.get(name)?.scrubbed.clone()))
            .collect()
    }
}

/// Erase the data of row `id` in place: data columns take their tombstone
/// values, unknown fields and members go. The day it was on (if any) is
/// recorded so derived data recomputes it.
pub(crate) fn scrub_row(conn: &Connection, spec: &TableSpec, id: Uuid) -> Result<(), Error> {
    let key = id.as_bytes().as_slice();
    if spec.columns.contains(&"day") {
        conn.execute(
            &format!(
                "INSERT OR IGNORE INTO derived_touched_day (day)
                 SELECT day FROM {} WHERE id = ?1",
                spec.table
            ),
            [key],
        )?;
    }
    let columns = Columns::of(conn, spec.table)?;
    let natural = crate::spec::natural_key(spec.entity);
    let mut assignments = Vec::with_capacity(spec.columns.len());
    let mut params: Vec<Value> = vec![Value::Blob(key.to_vec())];
    for (name, value) in spec.columns.iter().zip(columns.scrubbed(spec)?) {
        if natural.contains(name) {
            continue;
        }
        params.push(value);
        assignments.push(format!("{name} = ?{}", params.len()));
    }
    assignments.push("extra = NULL".to_owned());
    conn.execute(
        &format!(
            "UPDATE {} SET {} WHERE id = ?1",
            spec.table,
            assignments.join(", ")
        ),
        params_from_iter(params),
    )?;
    if let Some(members) = spec.members {
        conn.execute(
            &format!(
                "DELETE FROM {} WHERE {} = ?1",
                members.table, members.parent
            ),
            [key],
        )?;
    }
    Ok(())
}

fn put_value(record: &mut Tlv, tag: u16, value: &Value) {
    match value {
        Value::Null | Value::Real(_) => {}
        Value::Integer(int) => {
            record.put_int(tag, *int);
        }
        Value::Text(text) => {
            record.put_text(tag, text);
        }
        Value::Blob(bytes) => {
            record.put_bytes(tag, bytes);
        }
    }
}

fn get_value(record: &Tlv, tag: u16, column: &Column) -> Result<Value, TlvError> {
    if !record.contains(tag) {
        return Ok(column.default.clone());
    }
    Ok(match column.class {
        Class::Integer => record.int(tag)?.map_or(Value::Null, Value::Integer),
        Class::Text => record
            .text(tag)?
            .map_or(Value::Null, |text| Value::Text(text.to_owned())),
        Class::Blob => record
            .bytes(tag)
            .map_or(Value::Null, |bytes| Value::Blob(bytes.to_vec())),
    })
}

/// Add the fields of a stored `extra` that the record does not set (tags that
/// became columns since are already set and win).
fn fill_extra(record: &mut Tlv, extra: &Value) -> Result<(), Error> {
    if let Value::Blob(extra) = extra {
        record.fill_from(&Tlv::decode(extra, PAYLOAD_LIMIT)?);
    }
    Ok(())
}

fn member_tag(index: usize) -> Result<u16, Error> {
    u16::try_from(index + 1).map_err(|_| Error::OutOfRange("members"))
}

/// Payload of row `id`, or `None` when the row is gone. A tombstone carries
/// `deleted_at` and its field clocks only ([`myos_sync_wire::merge::scrub`]).
pub(crate) fn build(
    conn: &Connection,
    spec: &TableSpec,
    id: Uuid,
) -> Result<Option<Vec<u8>>, Error> {
    Ok(build_record(conn, spec, id)?.map(|record| record.encode()))
}

/// [`build`] as a record (with the stored field clocks at
/// [`TAG_FIELD_HLC`] for tables merged per field).
pub(crate) fn build_record(
    conn: &Connection,
    spec: &TableSpec,
    id: Uuid,
) -> Result<Option<Tlv>, Error> {
    let sql = format!(
        "SELECT deleted_at, extra, {}, {} FROM {} WHERE id = ?1",
        if spec.per_field { "field_hlc" } else { "NULL" },
        spec.columns.join(", "),
        spec.table
    );
    let row: Option<Vec<Value>> = conn
        .query_row(&sql, [id.as_bytes().as_slice()], |row| {
            (0..spec.columns.len() + 3)
                .map(|at| row.get::<_, Value>(at))
                .collect()
        })
        .optional()?;
    let Some(values) = row else {
        return Ok(None);
    };
    let mut record = Tlv::default();
    put_value(&mut record, TAG_DELETED_AT, &values[0]);
    for (index, value) in values[3..].iter().enumerate() {
        put_value(&mut record, TableSpec::tag(index), value);
    }
    if let Some(members) = spec.members {
        record.put_record(TAG_MEMBERS, &build_members(conn, members, id)?);
    }
    put_value(&mut record, TAG_FIELD_HLC, &values[2]);
    fill_extra(&mut record, &values[1])?;
    Ok(Some(myos_sync_wire::merge::scrub(&record)?))
}

fn build_members(conn: &Connection, members: Members, id: Uuid) -> Result<Tlv, Error> {
    let columns = members.columns.join(", ");
    let sql = format!(
        "SELECT extra, {columns} FROM {} WHERE {} = ?1 ORDER BY {columns}",
        members.table, members.parent,
    );
    let mut statement = conn.prepare_cached(&sql)?;
    let mut rows = statement.query([id.as_bytes().as_slice()])?;
    let mut list = Tlv::default();
    let mut position: u16 = 0;
    while let Some(row) = rows.next()? {
        position = position
            .checked_add(1)
            .ok_or(Error::OutOfRange("members"))?;
        let mut member = Tlv::default();
        for index in 0..members.columns.len() {
            put_value(
                &mut member,
                member_tag(index)?,
                &row.get::<_, Value>(index + 1)?,
            );
        }
        fill_extra(&mut member, &row.get::<_, Value>(0)?)?;
        list.put_record(position, &member);
    }
    Ok(list)
}

/// A decoded payload ready to write.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Decoded {
    /// `deleted_at` (NULL when live).
    pub(crate) deleted_at: Value,
    /// Data column values, in spec order.
    pub(crate) values: Vec<Value>,
    /// Member rows: values in member column order, then their `extra`.
    pub(crate) members: Vec<(Vec<Value>, Value)>,
    /// Unknown tags, stored in `extra` (replacing what was there).
    pub(crate) extra: Value,
    /// Field clocks record (tag 999), stored in `field_hlc`.
    pub(crate) field_clocks: Value,
}

impl Decoded {
    /// Value of column `name`, if the spec has it.
    pub(crate) fn value(&self, spec: &TableSpec, name: &str) -> Option<&Value> {
        spec.columns
            .iter()
            .position(|column| *column == name)
            .and_then(|index| self.values.get(index))
    }
}

fn encode_unknown(unknown: &Tlv) -> Value {
    if unknown.is_empty() {
        Value::Null
    } else {
        Value::Blob(unknown.encode())
    }
}

/// Decode `payload` for `spec`.
pub(crate) fn decode(
    payload: &[u8],
    spec: &TableSpec,
    columns: &Columns,
    member_columns: Option<&Columns>,
) -> Result<Decoded, Error> {
    let record = Tlv::decode(payload, PAYLOAD_LIMIT)?;
    let deleted_at = get_value(
        &record,
        TAG_DELETED_AT,
        &Column {
            class: Class::Integer,
            default: Value::Null,
            scrubbed: Value::Null,
        },
    )?;
    let mut known = vec![TAG_DELETED_AT, TAG_FIELD_HLC, TAG_MEMBERS];
    let mut values = Vec::with_capacity(spec.columns.len());
    for (index, name) in spec.columns.iter().enumerate() {
        let tag = TableSpec::tag(index);
        known.push(tag);
        values.push(get_value(&record, tag, columns.get(name)?)?);
    }
    if deleted_at != Value::Null {
        // A tombstone keeps no data, whatever an older sender put in it.
        return Ok(Decoded {
            deleted_at,
            values: columns.scrubbed(spec)?,
            members: Vec::new(),
            extra: Value::Null,
            field_clocks: myos_sync_wire::merge::scrub(&record)?
                .bytes(TAG_FIELD_HLC)
                .map_or(Value::Null, |bytes| Value::Blob(bytes.to_vec())),
        });
    }
    let mut members = Vec::new();
    if let (Some(spec_members), Some(member_columns)) = (spec.members, member_columns)
        && let Some(list) = record.record(TAG_MEMBERS, PAYLOAD_LIMIT)?
    {
        for position in list.tags() {
            let member = list
                .record(position, PAYLOAD_LIMIT)?
                .ok_or(TlvError::Malformed { tag: position })?;
            let mut row = Vec::with_capacity(spec_members.columns.len());
            let mut member_known = Vec::with_capacity(spec_members.columns.len());
            for (index, name) in spec_members.columns.iter().enumerate() {
                let tag = member_tag(index)?;
                member_known.push(tag);
                row.push(get_value(&member, tag, member_columns.get(name)?)?);
            }
            members.push((row, encode_unknown(&member.unknown(&member_known))));
        }
    }
    Ok(Decoded {
        deleted_at,
        values,
        members,
        extra: encode_unknown(&record.unknown(&known)),
        field_clocks: record
            .bytes(TAG_FIELD_HLC)
            .map_or(Value::Null, |bytes| Value::Blob(bytes.to_vec())),
    })
}

/// Sync stamp written with a remote row.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RowStamp {
    pub(crate) hlc: i64,
    pub(crate) node: i64,
    pub(crate) server_rev: i64,
    pub(crate) local_seq: i64,
}

/// Write `decoded` as row `id` (insert, or update every payload column), and
/// replace its members. Never `INSERT OR REPLACE`: that would cascade-delete
/// members of other parents' rows sharing the key.
pub(crate) fn write(
    conn: &Connection,
    spec: &TableSpec,
    id: Uuid,
    decoded: &Decoded,
    stamp: RowStamp,
) -> Result<(), Error> {
    if decoded.deleted_at != Value::Null {
        return write_tombstone(conn, spec, id, decoded, stamp);
    }
    let mut columns: Vec<&str> = spec.columns.to_vec();
    columns.extend([
        "deleted_at",
        "extra",
        "hlc",
        "node",
        "server_rev",
        "local_seq",
    ]);
    if spec.per_field {
        columns.push("field_hlc");
    }
    let placeholders: Vec<String> = (1..=columns.len() + 1).map(|n| format!("?{n}")).collect();
    let updates: Vec<String> = columns
        .iter()
        .map(|name| format!("{name} = excluded.{name}"))
        .collect();
    let sql = format!(
        "INSERT INTO {table} (id, {columns}) VALUES ({placeholders})
         ON CONFLICT (id) DO UPDATE SET {updates}",
        table = spec.table,
        columns = columns.join(", "),
        placeholders = placeholders.join(", "),
        updates = updates.join(", "),
    );
    let mut params: Vec<Value> = Vec::with_capacity(columns.len() + 1);
    params.push(Value::Blob(id.as_bytes().to_vec()));
    params.extend(decoded.values.iter().cloned());
    params.push(decoded.deleted_at.clone());
    params.push(decoded.extra.clone());
    params.extend([
        Value::Integer(stamp.hlc),
        Value::Integer(stamp.node),
        Value::Integer(stamp.server_rev),
        Value::Integer(stamp.local_seq),
    ]);
    if spec.per_field {
        params.push(decoded.field_clocks.clone());
    }
    conn.execute(&sql, params_from_iter(params))?;
    if let Some(members) = spec.members {
        conn.execute(
            &format!(
                "DELETE FROM {} WHERE {} = ?1",
                members.table, members.parent
            ),
            [id.as_bytes().as_slice()],
        )?;
        let sql = format!(
            "INSERT INTO {} ({}, {}, extra) VALUES ({})",
            members.table,
            members.parent,
            members.columns.join(", "),
            (1..=members.columns.len() + 2)
                .map(|n| format!("?{n}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        for (row, extra) in &decoded.members {
            let mut params = Vec::with_capacity(row.len() + 2);
            params.push(Value::Blob(id.as_bytes().to_vec()));
            params.extend(row.iter().cloned());
            params.push(extra.clone());
            conn.execute(&sql, params_from_iter(params))?;
        }
    }
    Ok(())
}

/// Write a remote tombstone over row `id`: its data is erased, its natural
/// key stays. A row this device never had is not created (nothing would
/// read it; a later write of a natural key is a restore anyway).
fn write_tombstone(
    conn: &Connection,
    spec: &TableSpec,
    id: Uuid,
    decoded: &Decoded,
    stamp: RowStamp,
) -> Result<(), Error> {
    let changed = conn.execute(
        &format!(
            "UPDATE {} SET deleted_at = ?2, hlc = ?3, node = ?4, server_rev = ?5, local_seq = ?6{}
             WHERE id = ?1",
            spec.table,
            if spec.per_field {
                ", field_hlc = ?7"
            } else {
                ""
            },
        ),
        params_from_iter(
            [
                Value::Blob(id.as_bytes().to_vec()),
                decoded.deleted_at.clone(),
                Value::Integer(stamp.hlc),
                Value::Integer(stamp.node),
                Value::Integer(stamp.server_rev),
                Value::Integer(stamp.local_seq),
            ]
            .into_iter()
            .chain(spec.per_field.then(|| decoded.field_clocks.clone())),
        ),
    )?;
    if changed > 0 {
        scrub_row(conn, spec, id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::TABLES;
    use crate::{DatabaseKey, Store};

    /// Every table accepts a row made only of tombstone values (the placeholders
    /// satisfy every check), and a tombstone payload decodes to them.
    #[test]
    fn every_table_accepts_its_tombstone_values() {
        let key = DatabaseKey::generate().expect("invariant: key generation works");
        let store = Store::open_in_memory(&key).expect("invariant: memory store opens");
        let conn = store.conn();
        let mut failures = Vec::new();
        for spec in TABLES {
            let columns = Columns::of(conn, spec.table).expect("invariant: table exists");
            let values = columns
                .scrubbed(spec)
                .expect("invariant: spec columns exist");
            let names = spec.columns.join(", ");
            let placeholders: Vec<String> = (2..=spec.columns.len() + 1)
                .map(|n| format!("?{n}"))
                .collect();
            let mut params = vec![Value::Blob(Uuid::now_v7().as_bytes().to_vec())];
            params.extend(values);
            let sql = format!(
                "INSERT INTO {} (id, {names}, deleted_at, hlc, node, local_seq)
                 VALUES (?1, {}, 1, 1, 1, 1)",
                spec.table,
                placeholders.join(", ")
            );
            if let Err(error) = conn.execute(&sql, params_from_iter(params)) {
                failures.push(format!("{}: {error}", spec.table));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
