# Development

## Tests

`cargo xtask doctor` shows what is missing on this computer. `cargo xtask test` runs all checks.

The server tests need PostgreSQL 14 or newer with a user that may make databases and roles. It must not be a superuser, because PostgreSQL does not separate businesses for superusers.

```
sudo -u postgres psql -c "CREATE ROLE bos_test LOGIN PASSWORD 'bos_test' CREATEDB CREATEROLE"
```

Another address: set `BOS_TEST_DATABASE_URL`, such as `postgres://user:password@host:5432/postgres`. Every test makes its own database and removes it afterwards.

Random tests print their start number. Repeat one with `SEED=205 cargo test -p bos-storage-pg --test repeated`.
