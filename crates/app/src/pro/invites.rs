//! D4's "Importar": a CSV of clients (name and e-mail) read into the rows
//! the server mails invitations to.
//!
//! Comma, semicolon or tab separated, quotes as in RFC 4180, an optional
//! header naming the columns (`name` / `nombre`, `email` / `e-mail` /
//! `correo`, any case). Without a header the column holding an `@` is the
//! address and the first other one the name. Blank lines are skipped;
//! repeated addresses (any case) are kept once.

/// Most rows one import sends (the server's limit per request).
pub const IMPORT_MAX: usize = myos_api::links::EMAIL_INVITES_MAX;

/// One row of the file.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportRow {
    /// Line number in the file (1 = first line).
    pub line: usize,
    /// Name, when the row has one.
    pub name: Option<String>,
    /// Address as written (trimmed).
    pub email: String,
}

// Manual: an address is personal data and never printed.
impl std::fmt::Debug for ImportRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportRow")
            .field("line", &self.line)
            .finish_non_exhaustive()
    }
}

/// What a file held.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportFile {
    /// Rows with an address that looks like one, in file order.
    pub rows: Vec<ImportRow>,
    /// Lines without one (line numbers).
    pub rejected: Vec<usize>,
    /// Rows past [`IMPORT_MAX`] left out.
    pub over_limit: usize,
}

/// Why a file cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    /// Not UTF-8 text.
    #[error("the file is not text")]
    NotText,
    /// No row with an address.
    #[error("the file has no addresses")]
    Empty,
}

/// Split one line on `separator`, honouring quotes.
fn fields(line: &str, separator: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == separator && !quoted => out.push(std::mem::take(&mut field)),
            c => field.push(c),
        }
    }
    out.push(field);
    out.into_iter()
        .map(|field| field.trim().to_owned())
        .collect()
}

/// Whether `text` looks like an address (one `@` between two non-empty
/// parts, a dot after it, no blanks); the server checks it again.
fn looks_like_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !text.chars().any(char::is_whitespace)
        && text.len() <= myos_api::links::EMAIL_MAX
}

fn header_column(cells: &[String], names: &[&str]) -> Option<usize> {
    cells.iter().position(|cell| {
        let cell = cell.to_lowercase();
        names.iter().any(|name| cell == *name)
    })
}

/// Read a CSV of clients.
pub fn parse(bytes: &[u8]) -> Result<ImportFile, ImportError> {
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::NotText)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<(usize, &str)> = text
        .lines()
        .enumerate()
        .map(|(at, line)| (at + 1, line))
        .filter(|(_, line)| !line.trim().is_empty())
        .collect();
    let Some((_, first)) = lines.first() else {
        return Err(ImportError::Empty);
    };
    let separator = [';', '\t', ',']
        .into_iter()
        .max_by_key(|separator| first.matches(*separator).count())
        .unwrap_or(',');
    let head = fields(first, separator);
    let email_column = header_column(&head, &["email", "e-mail", "correo", "mail"]);
    let name_column = header_column(&head, &["name", "nombre", "client", "cliente"]);
    let skip = usize::from(email_column.is_some());
    let mut file = ImportFile::default();
    let mut seen = std::collections::HashSet::new();
    for (line, text) in lines.into_iter().skip(skip) {
        let cells = fields(text, separator);
        let email_at =
            email_column.or_else(|| cells.iter().position(|cell| looks_like_email(cell)));
        let Some(email) = email_at
            .and_then(|at| cells.get(at))
            .filter(|cell| looks_like_email(cell))
        else {
            file.rejected.push(line);
            continue;
        };
        if !seen.insert(email.to_lowercase()) {
            continue;
        }
        let name = name_column
            .or_else(|| (0..cells.len()).find(|at| Some(*at) != email_at))
            .and_then(|at| cells.get(at))
            .filter(|name| myos_api::common::valid_text(name, myos_api::links::CLIENT_NAME_MAX))
            .cloned();
        if file.rows.len() == IMPORT_MAX {
            file.over_limit += 1;
            continue;
        }
        file.rows.push(ImportRow {
            line,
            name,
            email: email.clone(),
        });
    }
    if file.rows.is_empty() {
        return Err(ImportError::Empty);
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_separators_and_quotes() {
        let file = parse(
            "\u{feff}Nombre;Correo\n\"Acosta; Sofía\";sofia@example.com\n\nTomás;bad\n;ana@example.com\nOtra;SOFIA@example.com\n"
                .as_bytes(),
        )
        .expect("read");
        assert_eq!(file.rows.len(), 2);
        assert_eq!(file.rows[0].name.as_deref(), Some("Acosta; Sofía"));
        assert_eq!(file.rows[0].line, 2);
        assert_eq!(file.rows[1].name, None, "an empty name");
        assert_eq!(file.rejected, vec![4]);
    }

    #[test]
    fn without_a_header_the_address_is_found() {
        let file = parse(b"ana@example.com,Ana\nLeo,leo@example.org\n").expect("read");
        assert_eq!(
            file.rows
                .iter()
                .map(|row| (row.name.clone(), row.email.clone()))
                .collect::<Vec<_>>(),
            vec![
                (Some("Ana".to_owned()), "ana@example.com".to_owned()),
                (Some("Leo".to_owned()), "leo@example.org".to_owned()),
            ]
        );
        assert_eq!(parse(b"\xff\xfe"), Err(ImportError::NotText));
        assert_eq!(parse(b"name,email\n"), Err(ImportError::Empty));
        let many = (0..60)
            .map(|at| format!("c{at}@example.com"))
            .collect::<Vec<_>>()
            .join("\n");
        let file = parse(many.as_bytes()).expect("read");
        assert_eq!((file.rows.len(), file.over_limit), (IMPORT_MAX, 10));
    }
}
