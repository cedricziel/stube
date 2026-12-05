<img src="assets/icon.svg" width="64" height="64" alt="">

# Stube

A modular, self-hosted home server. Stube has a thin Rust core that owns identity, permissions, storage, jobs and search, and feature modules that plug into it. Flutter apps are the mobile clients, and every capability is also exposed to AI agents over the Model Context Protocol (MCP).

Stube is at an early stage: the core skeleton exists, and Files and Photos are the first planned modules.

## Run it

```bash
cargo run -p stube
curl http://127.0.0.1:8080/.well-known/stube
```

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
