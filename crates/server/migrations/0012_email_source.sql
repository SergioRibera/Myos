-- The address blocks that signed in to an address with a mailed code: they
-- keep getting codes for it at once while a flood from other blocks makes
-- new blocks wait between codes. Keyed hashes only, kept 90 days.
CREATE TABLE email_source (
  email_hash  bytea       NOT NULL CHECK (octet_length(email_hash) = 32),
  source_hash bytea       NOT NULL CHECK (octet_length(source_hash) = 32),
  verified_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (email_hash, source_hash)
);
ALTER TABLE email_source ENABLE ROW LEVEL SECURITY;
ALTER TABLE email_source FORCE ROW LEVEL SECURITY;
CREATE POLICY auth ON email_source TO myos_runtime
  USING (current_setting('app.scope', true) = 'auth')
  WITH CHECK (current_setting('app.scope', true) = 'auth');
CREATE POLICY maintenance ON email_source TO myos_runtime
  USING (current_setting('app.maintenance', true) = 'on');
GRANT SELECT, INSERT, UPDATE, DELETE ON email_source TO myos_runtime;

-- Codes used in the last day already name blocks that signed in. Row-level
-- security is lifted for the backfill only (FORCE applies the policies to
-- the owner, and none lets it read or write); one transaction, so no
-- other session sees the tables without it.
ALTER TABLE email_code NO FORCE ROW LEVEL SECURITY;
ALTER TABLE email_source NO FORCE ROW LEVEL SECURITY;
INSERT INTO email_source (email_hash, source_hash, verified_at)
SELECT email_hash, source_hash, max(consumed_at) FROM email_code
WHERE consumed_at IS NOT NULL AND source_hash IS NOT NULL
GROUP BY email_hash, source_hash;
ALTER TABLE email_code FORCE ROW LEVEL SECURITY;
ALTER TABLE email_source FORCE ROW LEVEL SECURITY;
