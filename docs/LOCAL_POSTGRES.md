# Local PostgreSQL setup

This project uses PostgreSQL 17. Keep local credentials in .env; never commit real passwords or signing keys.

## Install and start PostgreSQL

Install PostgreSQL 17 using the official installer for your operating system. On Windows, find the service name selected during installation:

    Get-Service *postgres*

Start the service using that name. Make sure PostgreSQL client tools (psql and createdb) are available in PATH, or add the installation's bin directory to the current shell's PATH.

## Create local databases

Create an application database and a separate test database. Use a local PostgreSQL role with permissions on both databases:

    CREATE ROLE markdown_editor LOGIN PASSWORD '<choose-a-local-password>';
    CREATE DATABASE markdown_editor OWNER markdown_editor;
    CREATE DATABASE markdown_editor_test OWNER markdown_editor;

Run these statements using psql as a PostgreSQL administrator.

## Configure the application

From the repository root, copy the sample environment file and edit it:

    Copy-Item .env.example .env

Set DATABASE_URL to the application database and replace JWT_SECRET with a high-entropy random value of at least 32 bytes. The sample values are placeholders and the application rejects the placeholder JWT secret.

For example:

    DATABASE_URL=postgres://markdown_editor:<password>@localhost:5432/markdown_editor
    JWT_SECRET=<random-secret-of-at-least-32-bytes>

## Apply the schema

For a new, empty database, run both migrations in order from the repository root:

    psql -h localhost -U markdown_editor -d markdown_editor -v ON_ERROR_STOP=1 -f migrations/0001_init.sql
    psql -h localhost -U markdown_editor -d markdown_editor -v ON_ERROR_STOP=1 -f migrations/0002_document_history.sql

Enter the local database password at each prompt. The server does not apply migrations automatically. `/health` checks the original business tables and does not confirm that history is available.

For an existing database that already has `0001`, back it up and verify that the backup can be restored before applying `0002` once. For example, use `pg_dump -Fc` with the database connection parameters and keep the resulting backup in a secure location. Apply only migrations that have not already been applied. The project does not maintain a migration ledger, so record the applied version in your deployment procedure.

Migration `0002` takes a lock while it creates a snapshot of each existing document and installs the history trigger. Writes wait until the transaction completes. Earlier versions that were not stored before the migration cannot be reconstructed. After migration, the trigger also captures versioned writes from older server instances. On an unmigrated database the existing document APIs remain available, while history endpoints return HTTP 503 until `0002` is applied. Deleting a document also deletes its history.

## Run database-backed tests

Set TEST_DATABASE_URL to the dedicated test database, then run:

    $env:TEST_DATABASE_URL = "postgres://markdown_editor:<password>@localhost:5432/markdown_editor_test"
    cargo test --locked --all-targets -- --ignored

The integration tests create isolated schemas inside this database and clean them up through the CI workflow. Do not point TEST_DATABASE_URL at production or a database containing user data.
