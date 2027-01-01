# Spec Delta

## Purpose

Shows where photos were taken on a map that works without any external service, and names places offline, over REST and MCP.

## ADDED Requirements

### Requirement: Map clusters over the caller's library

`GET /api/photos/v1/map/clusters` and `photos_map_clusters` SHALL take a bounding box and a zoom 0–20, and SHALL return at most 2 000 clusters (mean position, count, area, cover and the place its photos share) of the geotagged assets in the caller's library, the archive included, never the caller's hidden ones. The area of a cluster SHALL hold its assets and no others, so that it can be asked for as a box. Boxes crossing the antimeridian SHALL work.

#### Scenario: World view

- **WHEN** a member with photos in 12 countries requests zoom 2 over the whole world
- **THEN** the response contains clusters whose counts sum to the member's geotagged visible assets

#### Scenario: Street level

- **WHEN** the member requests zoom 18 over the area of a cluster whose photos were taken in two streets
- **THEN** each street is a cluster of its own and their counts sum to that of the first

#### Scenario: What a cluster is called

- **WHEN** a cluster holds photos of Munich and Nuremberg
- **THEN** its place has the region `Bavaria` and the country but no city, in the language of the reader

#### Scenario: Antimeridian

- **WHEN** the box is `170,-20,-170,0`
- **THEN** assets on both sides of 180° are included

#### Scenario: Another member's private location

- **WHEN** another member's private geotagged photo, or one the caller sees only through an album, lies inside the box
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

### Requirement: The photos of an area are a timeline

`GET /api/photos/v1/timeline/buckets` and `/{key}` SHALL take `bbox`, in the form of a cluster's area, instead of `view` and `person`, and SHALL list the assets of the caller's library taken in that box, the archive included and the caller's hidden ones left out.

#### Scenario: Open a cluster

- **WHEN** a member asks for the timeline with the area of a cluster of 12 photos
- **THEN** its months hold those 12 photos

#### Scenario: Somebody else's photo in the area

- **WHEN** another member's private photo was taken in the same box
- **THEN** it is in no month and no count

#### Scenario: Box and view together

- **WHEN** a request names `bbox` and `view` or `person`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

### Requirement: The world map ships with the server

`GET /api/photos/v1/map/basemap` SHALL serve a GeoJSON world map (RFC 7946) with land, lakes, borders and big towns named in English and German, compiled into the server, with an ETag. The map SHALL need no download, no setting and no other host, on the web and in the apps, and SHALL credit GeoNames.

#### Scenario: After a normal update

- **WHEN** a household's server is updated and a member opens the map
- **THEN** they see the world with their photos, and every request goes to the Stube origin

#### Scenario: Unauthenticated

- **WHEN** a request without credentials asks for the basemap
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

### Requirement: Members see where photos were taken

The Photos window on the web, Hub and the Photos app SHALL show a member the world with the clusters of their photos, each with its newest photo and its count and named by place and count for assistive technology. The map SHALL move by drag, pinch and wheel, by buttons and, on the web, by keyboard. Choosing a cluster SHALL zoom to it, or open its photos when it cannot be split further. A guest and a share link SHALL NOT be offered the map.

#### Scenario: From the world to a photo

- **WHEN** a member chooses the cluster `Munich, 12 photos` until it cannot be split
- **THEN** they see those photos by month and can open one

#### Scenario: No photo has a place

- **WHEN** no photo in the library has a location
- **THEN** the map says so and why

#### Scenario: Guest

- **WHEN** a guest opens the address of the map
- **THEN** they are sent to their photos
