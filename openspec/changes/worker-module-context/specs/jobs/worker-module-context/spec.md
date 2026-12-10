## Purpose

Allows a module job handler to use its declared, authorization-bound core services when its queue runs in a separate worker process.

## ADDED Requirements

### Requirement: Worker queue owners receive module contexts
The system SHALL make the same capability-bound module services available to modules that own job kinds on a worker's selected queues, without starting their full module lifecycle.

#### Scenario: Selected queue owner receives a worker context
- **WHEN** a worker starts with a queue containing a registered module job kind
- **THEN** that module receives a context bound to its manifest capabilities before the worker handles jobs
- **AND** the module's normal start and stop lifecycle methods are not called in the worker

#### Scenario: Unselected module receives no worker context
- **WHEN** a worker starts with queues that contain no job kind contributed by a module
- **THEN** that module receives no worker context
- **AND** its services and job handlers remain unavailable in that worker

#### Scenario: Worker context preserves capability authorization
- **WHEN** a job handler uses a service from its worker context for a principal without the required permission
- **THEN** the service denies the operation using the same authorization behavior as the server process

#### Scenario: Worker retains only configured queues
- **WHEN** a worker starts with a configured queue set
- **THEN** it handles jobs only from that set even when other module contexts are initialized
