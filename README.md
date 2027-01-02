<img src="docs/design/stube-mark-candidate.svg" width="64" height="64" alt="">

# Stube

**A home cloud your family can use together.** Stube keeps your household's files, photos, calendar and contacts on a server you run. Everyone signs in with their own account and decides which files and albums to share.

[Website](https://getstube.dev) · [Guides](https://getstube.dev/docs/) · [Roadmap](docs/roadmap.md) · [Report a problem](https://github.com/cedricziel/stube/issues)

![The household calendar on the web, with sample events](docs/calendar/month.png)

> [!WARNING]
> **Early preview.** Stube is in active development and has no stable release. Try it with copies, and keep your originals where they are.

## What's inside

- **Files:** a private home folder for each person, sharing to read or to edit, and a trash.
- **Photos:** a library by date, and albums you can share with people in your household.
- **Calendar and Contacts:** shared by the household, and open to phone apps over CalDAV and CardDAV.
- **Tasks:** shopping lists and weekly chores.
- **Music:** the collection you already own.

Calendar, contacts and tasks have no private entries yet: everyone in the household except guests can see and change them. Calendar stays off until an administrator turns it on under **Admin → Apps**.

| Share a folder, to read or to edit | Browse photos by date |
| --- | --- |
| ![Files: the folder Summer trip, where Grace can edit and Ada can view](docs/images/files/sharing.png) | ![Photos: the timeline for August 2026, with drawn sample pictures](docs/images/photos/library-web.png) |
| **Split up the chores and the packing** | **Keep the household's contacts in one place** |
| ![Tasks: the list Summer trip, with a weekly task for Grace](docs/images/tasks/list.png) | ![Contacts: the household address book with one contact open](docs/contacts/contact.png) |

The pictures show the web version with made-up people and files.

## What works today

| Where | State |
| --- | --- |
| Web browser | Ready to try: all six apps, settings and administration |
| iPhone, iPad and Mac | In testing, not in the App Store |
| [Apple TV](clients/apps/tv/README.md) | Developer build for photo albums, videos and music. Remote testing pending. |
| Android | Not verified: nobody has checked photo backup on a physical phone |
| Backup and restore | Ready to try: rehearse a restore before you rely on it |

## Try it

You need Linux on Intel/AMD or ARM, with Docker Compose.

1. Get the code and create the settings:

   ```bash
   git clone https://github.com/cedricziel/stube.git
   cd stube/deploy/compose
   ./init.sh
   ```

2. In `.env`, set `STUBE_SERVER__PUBLIC_URL=http://localhost:8080` to try Stube on this machine only. For other devices, use the HTTPS address they will open.

3. Start Stube and read the one-time setup token:

   ```bash
   docker compose up -d --wait
   docker compose exec -T stube cat /data/setup-token
   ```

4. Open `http://localhost:8080/setup?token=TOKEN`, with your own address and token, and create your household.

The default image follows the `main` branch. Before you keep anything important in Stube, [set up backups and practise a restore](docs/operations/backup.md).

## Look after it

- [Let people sign in with an account they already have](docs/sign-in-providers.md)
- [Help someone who is locked out](docs/operations/account-recovery.md)
- [Bring back a deleted household](docs/operations/deleted-household.md)
- [Free disk space nothing uses any more](docs/unused-file-cleanup.md)

## How it's built

A small Rust core owns identity, permissions, storage, jobs and search. Each app is a module on top of it that uses only the public SDK, `stube-sdk`. The web client is written in Svelte and the mobile and Mac apps in Flutter.

What people can do in Stube is also available through a REST API and to AI assistants over the Model Context Protocol (MCP). With Compose, MCP is off until you turn it on, and each person approves what an assistant may access.

| Folder | What's in it |
| --- | --- |
| `server/crates` | The core, the SDK and one crate per app, with its web interface |
| `clients` | Flutter apps, shared Dart packages and the SwiftUI Apple TV app |
| `web` | The web desktop and its shared components |
| `website` | getstube.dev, built from `docs` |
| `openspec` | Specifications and planned changes |

## Develop

To build everything you need stable Rust, Flutter, Python 3.9 or later, the Node.js version in `.nvmrc`, and pnpm.

The server starts only when it finds `vips` and `ffmpeg` (`libvips-tools` and `ffmpeg` on Debian). It also needs PostgreSQL built with ICU support and with the pgvector extension, and a database role that is not a superuser. The PostgreSQL images that Stube names and the Debian packages have ICU; without it the server stops at a Files migration with "ICU is not supported in this build". If you use another database image, check it before you update: `SELECT count(*) FROM pg_collation WHERE collprovider = 'i';` answers 0 when ICU is missing. As a PostgreSQL administrator, run this in `psql`:

```sql
CREATE ROLE stube LOGIN PASSWORD 'stube';
CREATE DATABASE stube;
GRANT CONNECT, CREATE ON DATABASE stube TO stube;
REVOKE TEMPORARY ON DATABASE stube FROM PUBLIC;
\connect stube
CREATE EXTENSION vector;
```

Then build the web client and start the server:

```bash
make web
export STUBE_DATABASE__URL=postgres://stube:stube@127.0.0.1:5432/stube
export STUBE_SERVER__PUBLIC_URL=http://localhost:8080
cargo run -p stube
```

The first start prints the setup address. The server keeps its files in `./data`.

`make check` runs the full test suite. It also needs the OpenSpec command line, `npm install -g @fission-ai/openspec@2.3.0`, and either Docker or `STUBE_TEST_DATABASE_URL` for the database tests.

Larger changes start as an [OpenSpec](https://github.com/Fission-AI/OpenSpec) proposal in `openspec/`. [CLAUDE.md](CLAUDE.md) describes how we build, for people and coding agents alike.

## Security

Please report vulnerabilities privately, as described in the [security policy](SECURITY.md).

## License

Stube is free and open source under [AGPL-3.0](LICENSE). The [example module](examples/modules/inventory) and the four interface files that a module copies are under the [MIT license](examples/modules/inventory/LICENSE), so you can choose the license of your own module.
