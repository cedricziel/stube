# Third-party data

Stube ships this data inside the server. Code dependencies and their licences are checked by `cargo deny` (`deny.toml`).

## GeoNames

Photos finds the city, region and country of a photo from its coordinates, offline, with place names from [GeoNames](https://www.geonames.org/), licensed under [Creative Commons Attribution 4.0](https://creativecommons.org/licenses/by/4.0/).

We changed it: only places with at least 1 000 inhabitants (`cities1000`), without districts and historical places, with the region and country of each, and the English and German name of each from `alternateNamesV2`, packed into one compressed file, `server/crates/stube-geo/data/places.bin.gz`. The file is not edited by hand. `server/crates/stube-geo/data/geodata.lock.json` lists the source files, where they come from, when they were retrieved and their SHA-256. To build it again:

```sh
python3 scripts/geodata/generate.py <directory with the four GeoNames files>
```

No coordinate and no place name leaves the server.

The world map of Photos names the places with at least 50 000 inhabitants from the same file.

## Natural Earth

The land, lakes and borders of the world map come from [Natural Earth](https://www.naturalearthdata.com/) at 1:50m, which is in the public domain. We changed them: coordinates are rounded to two decimals and the attributes are left out. `server/crates/stube-geo/data/world.lock.json` lists the source files and their SHA-256. To build the map, `server/crates/stube-geo/data/world.geojson.gz`, again:

```sh
python3 scripts/geodata/basemap.py <directory with the three Natural Earth files>
```
