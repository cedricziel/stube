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

- About 725 MB of downloads: 680 MB for the models, once, and 47 MB for the worker's image. Every model file is checked before it is used.
- About 1 GB of memory, also while it has nothing to do, and 2 processor cores. The limit is 1.5 GB. Stube and its database go first when they need the processor. You can change both limits.
- A server with at least 4 GB of memory. Do not start the worker on a smaller one.

## What we measured

Measured on 30 December 2026 on a computer with a fast desktop processor from 2024 and 8 virtual cores, with PostgreSQL 19. A small home server is slower, and we have not measured one yet.

| | Server, database and worker share 8 cores | All of them share 2 cores |
| --- | --- | --- |
| Reading 1,000 photos you already have | 95 seconds | 116 seconds |
| Reading 1,000 new photos | 49 seconds | 59 seconds |

Photos you already have are read at half speed on purpose, so that Stube stays quick. The times are for reading only, not for making the previews. They are calculated from about 500 photos on 8 cores and 200 on 2 cores.

This is how long Stube took to answer on 2 cores. The first number is the typical time in milliseconds, and 95 of 100 answers were faster than the second.

| | Worker does nothing | Reads photos you already have | Reads new photos |
| --- | --- | --- | --- |
| List of files | 5 / 8 | 4 / 17 | 10 / 26 |
| Photos of a month | 4 / 6 | 4 / 17 | 7 / 34 |
| Search for words | 9 / 27 | 8 / 27 | 16 / 29 |

On 8 cores, the typical times grew by 3 milliseconds at most. There were 38 to 148 requests for each number, so take the second numbers as rough.

The worker used 966 MB of memory after the start and 1,033 MB at most. It keeps most of it after reading: 978 MB after 16 minutes without work.

## Where the models come from

The worker finds photos with a model that LAION published under the MIT licence. Stube converts it for its worker and offers it on its GitHub releases page. The download also holds two small models for finding faces, from OpenCV, under the MIT and Apache 2.0 licences. Stube uses those two only for households that have switched face recognition on. The people it finds appear in Photos under **People**, where members of the household can name them and open their photos. Everybody sees only people in photos that they may see anyway, and guests see nobody.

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

Only the first start needs the internet. For a server without it, start the worker once on another computer and copy its models. The names below are those of the Compose files of this repository. With a file of your own, use the name that `docker volume ls` shows for `models`.

1. On the other computer, pack the models into a file of about 680 MB, and the worker's image into a second one:

   ```sh
   docker run --rm --entrypoint tar -v stube_models:/models:ro \
     ghcr.io/cedricziel/stube-ml:edge -C /models -cf - . > models.tar
   docker save ghcr.io/cedricziel/stube-ml:edge > worker.tar
   ```

2. Bring `models.tar` and `worker.tar` to your server.
3. On your server, load the image and unpack the models before you start the worker:

   ```sh
   docker load < worker.tar
   docker run --rm -i --entrypoint tar -v stube_models:/models \
     ghcr.io/cedricziel/stube-ml:edge -C /models -xf - < models.tar
   ```

4. Start the worker as above. It checks the files and downloads nothing.

## The first reading

Stube reads new photos first, then the ones you already have, newest first. How long that takes depends on your processor and the size of your library; [What we measured](#what-we-measured) has two examples. It runs in the background, waits while photos are being uploaded and prepared, and continues where it stopped after a restart.

Until it is done, the launcher says under your results that photos are still being read and some may be missing.

If the worker is missing or has not answered for a while, people who manage the household see a line about it in **System → Search**.

## What is stored

For each photo, Stube stores a list of numbers that describes what the photo shows. It stays in Stube's database, together with a note of when the photo was read. The worker stores nothing but its models. Search texts are not stored.

When you delete a photo for good, its numbers are deleted with it.

## Recognise people

Stube can also find the people in your photos. This is off until somebody who manages the household switches it on, for the photos of everybody in it. Ask the people in your photos first.

1. On the web, open **System → Search**, switch on **Recognise people in photos** and confirm. Or, in the Photos app or in Hub, open **Albums → My albums → People**, choose **Switch on** and confirm.
2. Wait while Stube looks through the photos. Like the first reading, this can take hours.
3. Open **Photos → People** on the web. Choose somebody marked **Who is this?**, then **Add name**. In the Photos app and in Hub, **People** is under **Albums → My albums**, above the albums. Who has a name is also found by it in the search of the web desktop.

Stube is sometimes wrong. You can correct that on the page of the person, on the web and in the apps:

- **Somebody else is in a photo.** Choose **Select**, then the photos, then **Not this person**. In the apps, press and hold a photo to start.
- **Somebody is there twice.** Open **More actions → Same person as…**, choose the other one and confirm. This cannot be undone.
- **You do not want to see somebody in the list.** Choose **More actions → Hide person** on the web. To find them again, open **People** and choose **More actions → Show hidden people**. To bring them back, open their page and choose **More actions → Show in People again**.

Every change is for the whole household.

In Hub you also reach somebody with a name through the search: type the name and tap the person to see their photos.

Stube stores the place of each face in the photo, a list of numbers that describes how it looks, and the names you give. All of this stays in Stube's database. Members see a person only in photos that they may see anyway. Guests and people with a link see nobody.

When you switch it off, Stube stops looking for faces and hides the people, but keeps what it found. In the apps, this is **More actions → Stop finding people** in **People**. To delete that too, choose **Delete all face data** under **System → Search** on the web. This removes all faces, people and names of the household and cannot be undone.

An assistant that you connected to Stube can switch it on or off for you too, if you manage the household and gave it access to Photos. Stube asks you first. Connect an assistant again if you connected it before this was possible. An assistant cannot delete the face data.

## Switch it off for a household

To stop finding photos by what they show, open **System → Search** and switch off **Find photos by what they show**. You need to manage the household. Stube asks first, and then deletes what it read in the photos within a few minutes. The photos stay, and you still find them by their words. When you switch it on again, Stube reads all photos again.

## Stop the worker

You can stop the worker at any time. Search goes on with words. To delete what was read as well, switch the search off for each household first, as above.

To remove the worker, take out what you added. Its containers stay until you remove them, and they keep the volume in use.

With the Compose files of this repository:

```sh
docker compose --profile ml rm --stop --force ml ml-models
docker compose up -d --wait
docker volume rm stube_models
```

With a Compose file of your own, `docker compose up -d --remove-orphans` starts Stube again and removes the worker's containers. It removes every container of the same Compose project that is not in the file you start, so leave the option out if you run other services in that project from another file, and remove the containers of `ml`, `ml-models` and `ml-token` with `docker rm --force` instead. Then delete the volumes `models` and `ml_token`. Compose puts the name of your project before theirs; `docker volume ls` shows them.
