# Spec Delta: zip-unpack-compat

## Purpose

A ZIP that Stube streams opens with the tools people have: Finder, `unzip`, Windows Explorer.

## ADDED Requirements

### Requirement: Archives describe their entries plainly

Every ZIP that Stube streams (Files folder archives, Photos downloads) SHALL store its entries uncompressed with UTF-8 names and mark them as made by Unix with mode 0644 for files and 0755 for folders, folders also carrying the DOS directory attribute. The central directory entry of an entry below 4 GiB - 1 at an offset below 4 GiB - 1 SHALL carry its real 32-bit sizes and offset and no ZIP64 extra field.

#### Scenario: A small album downloaded on a Mac

- **WHEN** a member downloads an album of photos and opens the ZIP with Finder or `ditto -x -k`
- **THEN** every photo is extracted with the bytes it was uploaded with, readable by its owner, and folders can be opened

#### Scenario: Unpacked with unzip

- **WHEN** the same ZIP is unpacked with `unzip`
- **THEN** files have mode 0644 and folders 0755

### Requirement: ZIP64 only where a field needs it

An archive SHALL use ZIP64 per field and only where a value needs it: a size, an offset or an entry count of 4 GiB - 1 or 65,535 or more. An entry that uses ZIP64 SHALL declare version 45 to extract, any other entry 20. An entry declared smaller than 4 GiB - 1 whose body reaches 4 GiB - 1 bytes SHALL end the stream with an error.

#### Scenario: One large entry among small ones

- **WHEN** an archive holds a 5 GiB original followed by small files
- **THEN** only the large entry's central record carries 64-bit sizes, and the later entries carry a 64-bit offset only if they start past 4 GiB - 2

#### Scenario: An entry grows past what was declared

- **WHEN** the source of a file delivers 4 GiB - 1 bytes or more for an entry the caller declared smaller
- **THEN** the download fails as an interrupted stream and no archive with a wrong size is completed

#### Scenario: A very large archive

- **WHEN** an archive holds 65,535 entries or more, or its central directory starts at 4 GiB - 1 or later
- **THEN** it ends with a ZIP64 end record and locator, and only the end record fields that overflow carry their sentinel value
