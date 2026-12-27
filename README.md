<img src="assets/icon.svg" width="64" height="64" alt="">

# Stube

A modular, self-hosted home server. Stube has a thin Rust core that owns identity, permissions, storage, jobs and search, and feature modules that plug into it. Flutter apps are the mobile clients, and every capability is also exposed to AI agents over the Model Context Protocol (MCP).

In the web desktop, household administrators can enable modules from **Admin → Apps**. Calendar is off until an administrator turns it on there; Contacts, like the other apps, is on until turned off.

![Admin window showing the switches for Files, Music, and Photos](docs/screenshots/admin-apps.png)

See the [household roadmap](docs/roadmap.md) for priorities, proposed changes and the Nextcloud switching trial.

For Compose, [schedule a backup and rehearse a clean restore](docs/operations/backup.md) before relying on Stube for the only copy of a file. If someone is locked out, [make a recovery link](docs/operations/account-recovery.md).

## Run it

```bash
cargo run -p stube
curl http://127.0.0.1:8080/.well-known/stube
```

To free disk space that nothing uses any more, see [Cleaning up unused files](docs/unused-file-cleanup.md).

To let your household sign in with an OpenID Connect provider such as Kanidm, see [Sign in to Stube with your own identity provider](docs/sign-in-providers.md).

## Develop

Requires stable Rust, the Dart SDK (Flutter for the apps), Python 3.9 or later, and Node.js for the OpenSpec CLI that `make check` runs:

```bash
npm install -g @fission-ai/openspec@2.3.0
```

Then run everything CI runs:

```bash
make check
```

Changes are planned as [OpenSpec](https://github.com/Fission-AI/OpenSpec) changes under `openspec/`.

## License

[AGPL-3.0](LICENSE)
