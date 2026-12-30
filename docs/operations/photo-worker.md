---
title: Start the photo worker
description: Let your server read what photos show, within limits you set.
slug: photo-worker
---

# Start the photo worker

The photo worker is a second program beside Stube. It reads what your photos show, so that people can find a photo of a dog by typing "dog". It runs on your server: no photo and no search text leaves it.

You can search in German, English and many other languages. A search finds only photos that the person may open, as before.

Stube works without the worker. Search then finds names, places, dates and descriptions. An update never starts the worker by itself.

## What it needs

- About 680 MB for a download from Stube's releases on GitHub. This happens once. Every file is checked before it is used.
- Up to 1.5 GB of memory and 2 processor cores. Stube and its database go first when they need the processor. You can change both limits.
- A server with at least 4 GB of memory. Do not start the worker on a smaller one.

## Where the models come from

The worker finds photos with a model that LAION published under the MIT licence. Stube converts it for its worker and offers it on its GitHub releases page. The download also holds two small models for finding faces, from OpenCV, under the MIT and Apache 2.0 licences. Stube does not use those two yet.

The size and checksum of every file are built into the worker. It checks them after the download and at every start, and does not use a file that differs. The licences are saved beside the models.

## With the Compose files of this repository

1. Update Stube first. A server from before the worker does not start with the settings below.
2. In `deploy/compose/.env`, add `ml` to the profiles and set the address and the token file:

   ```sh
   COMPOSE_PROFILES=ml
   STUBE_MODULES__PHOTOS__ML_URL=http://ml:8091
   STUBE_MODULES__PHOTOS__ML_TOKEN_FILE=/keys/ml/token
   ```

   If you already use other profiles, separate them with commas, for example `backup,ml`. Stube creates the token itself.
3. Start it with `docker compose up -d --wait`. The first start waits for the download.
4. Check it with `docker compose ps ml`. The state is `healthy` when the worker is ready.

To change the limits, set `STUBE_ML_MEMORY` and `STUBE_ML_CPUS` in `.env`.

## With a Compose file of your own

Some systems take one Compose text, without `.env` and without profiles. Add the parts below to yours.

- Keep everything that your `stube` service has, and add the lines shown under `stube`.
- Your `stube` service then lists its networks. If it had no `networks` before, `default` keeps the one it used. If it had some, keep them and add `ml`.
- If your containers run as another user than `10001:10001`, use that user in all three places.

```yaml
services:
  stube:
    # Your own lines stay here.
    environment:
      STUBE_MODULES__PHOTOS__ML_URL: http://ml:8091
      STUBE_MODULES__PHOTOS__ML_TOKEN_FILE: /run/ml/token
    depends_on:
      ml-token: { condition: service_completed_successfully }
    volumes: [ml_token:/run/ml:ro]
    networks: [default, ml]

  # Creates the token that Stube and the worker share, once, and gives the worker its folder.
  ml-token:
    image: ghcr.io/cedricziel/stube-ml:edge
    user: "0:0"
    entrypoint: [/bin/sh, -c]
    command:
      - >-
        set -e;
        umask 077;
        chown 0:0 /run/ml;
        [ -s /run/ml/token ] || {
        od -An -vtx1 -N32 /dev/urandom | tr -d ' \n' > /run/ml/new;
        mv -f /run/ml/new /run/ml/token; };
        chown -R 10001:10001 /run/ml;
        chown 10001:10001 /models
    healthcheck: { disable: true }
    read_only: true
    cap_drop: [ALL]
    cap_add: [CHOWN]
    security_opt: [no-new-privileges:true]
    volumes: [ml_token:/run/ml, models:/models]
    network_mode: none
    restart: "no"

  # Downloads the models once and checks them.
  ml-models:
    image: ghcr.io/cedricziel/stube-ml:edge
    command: [fetch-models]
    user: 10001:10001
    depends_on:
      ml-token: { condition: service_completed_successfully }
    environment:
      STUBE_ML_MODELS: default
    healthcheck: { disable: true }
    read_only: true
    tmpfs: [/tmp]
    cap_drop: [ALL]
    security_opt: [no-new-privileges:true]
    volumes: [models:/models]
    restart: "no"

  ml:
    image: ghcr.io/cedricziel/stube-ml:edge
    command: [serve]
    user: 10001:10001
    depends_on:
      ml-token: { condition: service_completed_successfully }
      ml-models: { condition: service_completed_successfully }
    environment:
      STUBE_ML_MODELS: default
      STUBE_ML_TOKEN_FILE: /run/ml/token
      STUBE_ML_THREADS: 2
      STUBE_ML_MAX_MEMORY: 1GiB
    mem_limit: 1536m
    cpus: 2
    cpu_shares: 256
    healthcheck:
      test: [CMD, stube-ml, healthcheck]
      interval: 15s
      timeout: 5s
      retries: 5
      start_period: 120s
    read_only: true
    tmpfs: [/tmp]
    cap_drop: [ALL]
    security_opt: [no-new-privileges:true]
    volumes: [models:/models:ro, ml_token:/run/ml:ro]
    networks: [ml]
    restart: unless-stopped

networks:
  # No way out: the worker reaches Stube and nothing else.
  ml: { internal: true }

volumes:
  models: {}
  ml_token: {}
```

## Without an internet connection

Only the first start needs the internet. For a server without it, start the worker once on another computer, copy the content of its volume `models` to the volume of the same name on your server, and then start the worker there. It checks the files and downloads nothing.

## The first reading

Stube reads new photos first, then the ones you already have, newest first. How long that takes depends on your processor and the size of your library. It runs in the background, waits while photos are being uploaded and prepared, and continues where it stopped after a restart.

Until it is done, the launcher says under your results that photos are still being read and some may be missing.

If the worker is missing or has not answered for a while, people who manage the household see a line about it in **System → Search**.

## What is stored

For each photo, Stube stores a list of numbers that describes what the photo shows. It stays in Stube's database, together with a note of when the photo was read. The worker stores nothing but its models. Search texts are not stored.

When you delete a photo for good, its numbers are deleted with it.

## Switch it off for a household

Open **System → Search** and switch off **Find photos by what they show**. You need to manage the household. Stube asks first, and then deletes what it read in the photos within a few minutes. The photos stay, and you still find them by their words. When you switch it on again, Stube reads all photos again.

## Stop the worker

You can stop the worker at any time. Search goes on with words. To delete what was read as well, switch the search off for each household first, as above.

To remove the worker, take out what you added, start Stube again and delete the volume `models`.
