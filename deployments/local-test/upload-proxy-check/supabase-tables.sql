-- The auth and storage tables that a backup reads, empty.
CREATE SCHEMA auth;
CREATE SCHEMA storage;
DO $$
DECLARE name text;
BEGIN
  FOREACH name IN ARRAY ARRAY['users', 'identities', 'sessions', 'refresh_tokens', 'mfa_factors',
    'mfa_challenges', 'mfa_amr_claims', 'one_time_tokens', 'flow_state', 'saml_relay_states']
  LOOP
    EXECUTE format('CREATE TABLE auth.%I (id text)', name);
  END LOOP;
END $$;
CREATE TABLE auth.schema_migrations (version text);
CREATE TABLE storage.migrations (id int);
CREATE TABLE storage.buckets (id text, name text, public bool, file_size_limit bigint, allowed_mime_types text[]);
CREATE TABLE storage.objects (bucket_id text, name text, metadata jsonb);
