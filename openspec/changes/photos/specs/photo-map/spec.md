# Spec Delta

## Purpose

Shows where photos were taken on a map that works without any external service, and names places offline, over REST and MCP.

## ADDED Requirements

### Requirement: Map clusters over the caller's library

`GET /api/photos/v1/map/clusters` and `photos_map_clusters` SHALL take a bounding box, a zoom 0–20 and optional `from`, `to`, `view`, and SHALL return at most 2 000 clusters (mean position, count, cover) of the caller's visible geotagged assets, never the caller's hidden ones. Single assets SHALL be clusters of count 1; boxes crossing the antimeridian SHALL work.

#### Scenario: World view

- **WHEN** a member with photos in 12 countries requests zoom 2 over the whole world
- **THEN** the response contains clusters whose counts sum to the member's geotagged visible assets

#### Scenario: Street level

- **WHEN** the member requests zoom 18 around one address
- **THEN** each asset there is a cluster of count 1 with its own position

#### Scenario: Antimeridian

- **WHEN** the box is `170,-20,-170,0`
- **THEN** assets on both sides of 180° are included

#### Scenario: Another member's private location

- **WHEN** another member's private geotagged photo lies inside the box
- **THEN** it is in no cluster and no count

#### Scenario: Invalid box

- **WHEN** the box has `south` greater than `north`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Share-link principal

- **WHEN** a share-link principal requests clusters
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: REST and MCP agree

- **WHEN** a member calls `photos_map_clusters` and the REST endpoint with the same box and zoom
- **THEN** both return the same clusters

### Requirement: Reverse geocoding is offline

Photos SHALL name an asset's place (nearest place within 50 km, region, country code, English names) from the GeoNames extract distribution's geo-data fetch places in `/data/photos/geonames/`, with no download step and no network request of its own. Without the dataset, assets SHALL keep coordinates, `GET /api/photos/v1/status` SHALL report geocoding unavailable, and a recurring job SHALL fill names once it appears.

#### Scenario: Photo in Ljubljana

- **WHEN** a photo with GPS 46.0511, 14.5051 is indexed
- **THEN** its place is city `Ljubljana`, country `SI`, and the place names are in its search document

#### Scenario: Middle of the ocean

- **WHEN** a photo's position is more than 50 km from any populated place
- **THEN** it has no city but keeps its coordinates

#### Scenario: Dataset installed later

- **WHEN** the dataset is absent at first and installed before a restart
- **THEN** assets indexed earlier get place names without being re-derived

#### Scenario: No outbound traffic

- **WHEN** 1 000 geotagged photos are indexed
- **THEN** the server opens no outbound connection for geocoding

### Requirement: Basemap works offline, external tiles are opt-in

`GET /api/photos/v1/map/basemap` SHALL serve the public-domain GeoJSON basemap that distribution's geo-data fetch places in `/data/photos/basemap/`, with immutable caching, and SHALL answer 404 `urn:stube:problem:not-found` while it is absent. `GET /api/photos/v1/map/config` SHALL return the basemap URL and, only when the instance configures `[modules.photos.map] tile_url`, that tile source with its attribution. Share-link principals SHALL always get the offline basemap only.

#### Scenario: Default instance

- **WHEN** no tile URL is configured
- **THEN** the map config names only the offline basemap and the web UI fetches nothing from other hosts

#### Scenario: Configured tiles

- **WHEN** an admin configures `tile_url` and `attribution`
- **THEN** members' map config includes them and the UI shows the attribution

#### Scenario: Unauthenticated

- **WHEN** a request without credentials asks for the map config
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Basemap not fetched yet

- **WHEN** the geo-data fetch has not run and a member requests the basemap
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and the map view shows clusters on a plain background
