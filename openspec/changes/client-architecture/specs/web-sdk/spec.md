# Spec Delta

## Purpose

Gives module authors the TypeScript packages they need to build web UI on the public contract: contract types and framework-neutral helpers, a typed API client generated from the OpenAPI document, a Vite plugin that produces valid bundles, and shared components.

## ADDED Requirements

### Requirement: The SDK package carries the contract

`@stube/sdk` SHALL export the web contract types, the contract version, problem parsing, global-id and object-payload helpers, and client-route matching, and SHALL have no framework dependency so that `bundled` modules can share it.

#### Scenario: Same version on both sides

- **WHEN** the SDK's contract version and the server's web contract version differ
- **THEN** the workspace test that compares them fails

#### Scenario: No framework import

- **WHEN** the SDK package is built
- **THEN** its output imports neither `svelte` nor any other UI framework

### Requirement: API types are generated from the OpenAPI document

The SDK SHALL ship TypeScript types generated from `server/openapi.json`, and `make api-check` SHALL fail when the committed types differ from a fresh generation.

#### Scenario: Endpoint added without regeneration

- **WHEN** a change adds a REST operation and commits the OpenAPI document but not the TypeScript types
- **THEN** `make api-check` fails and names the generated file

### Requirement: The typed client turns problems into errors

`createApiClient` SHALL send requests through the context's API access and SHALL turn an `application/problem+json` response into an error exposing `type`, `title`, `status`, `detail` and field errors with JSON pointers.

#### Scenario: Validation problem

- **WHEN** a typed request answers 400 with problem type `urn:stube:problem:validation` and an error at `/name`
- **THEN** the client throws an error whose `type` is that URN and whose field errors contain `/name`

#### Scenario: Forbidden

- **WHEN** a typed request answers 403 with problem type `urn:stube:problem:forbidden`
- **THEN** the client throws an error with status 403 and that type, and no response body is parsed as data

### Requirement: Module UIs can be tested without a shell

The SDK SHALL provide a test context that implements `ModuleContext`, records window, navigation, toast and drag-and-drop calls, and serves API responses from fixtures.

#### Scenario: Unit test a mount

- **WHEN** a module test mounts its bundle with the test context and clicks a folder
- **THEN** the test can assert that `navigate` was called with the folder's route

### Requirement: The Vite plugin builds valid bundles

`@stube/vite-plugin` SHALL build a module UI into content-hashed ES module files, external stylesheets and a `stube-bundle.json` with the bundle metadata, externalising exactly the shared specifiers for the chosen runtime mode.

#### Scenario: Shared build

- **WHEN** a module with `runtime: "shared"` is built
- **THEN** its output imports `svelte` and `@stube/sdk` as bare specifiers and `stube-bundle.json` records the Svelte version

#### Scenario: Inline styles

- **WHEN** a Svelte component in the module has a `<style>` block
- **THEN** its CSS is emitted as a file listed under `css`, not injected at runtime

### Requirement: The Vite plugin rejects forbidden imports

The plugin SHALL fail the build for imports of shell sources, of `/assets/` or `/ui/` URLs, and of `svelte/*` subpaths the shell does not map; in `shared` mode it SHALL also fail when the resolved Svelte version differs from the shell's.

#### Scenario: Unmapped subpath

- **WHEN** a shared-runtime module imports a `svelte/*` path missing from the shared specifier list
- **THEN** the build fails naming the path

#### Scenario: Version drift in the workspace

- **WHEN** a module overrides the catalog's Svelte version and builds in shared mode
- **THEN** the build fails naming both versions

### Requirement: Bundle size budgets are enforced

The plugin SHALL fail the build when the gzip size of a bundle's entry and its static imports exceeds its budget (default 60 KB for modules); the shell's initial load SHALL stay within 80 KB gzip.

#### Scenario: Budget exceeded

- **WHEN** a module's entry and static imports compress to 70 KB with the default budget
- **THEN** the build fails and prints the measured size and the budget

### Requirement: Shared components follow the accessibility patterns

`@stube/ui` SHALL provide the shared components with the keyboard behaviour and roles of the matching WAI-ARIA Authoring Practices pattern, all visual values from design tokens, and loading, empty and error states where they apply.

#### Scenario: Menu keyboard

- **WHEN** focus is on a `MenuButton` and the user presses Enter, then the down arrow, then Escape
- **THEN** the menu opens with focus on its first item, focus moves to the second item, and the menu closes with focus back on the button

#### Scenario: List selection

- **WHEN** a user presses Shift and the down arrow twice in a multi-select `ListView`
- **THEN** three consecutive items are selected and the selection is announced

#### Scenario: Problem display

- **WHEN** `ProblemView` receives a problem with type `urn:stube:problem:forbidden` and a title
- **THEN** it shows that title and detail, and chooses its icon and actions by the type, not by the status alone

### Requirement: Icon buttons need a label

`IconButton` and any component that renders only an icon SHALL require an accessible label at compile time.

#### Scenario: Missing label

- **WHEN** a module uses `IconButton` without `label`
- **THEN** type checking fails
