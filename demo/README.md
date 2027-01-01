# Demo library

Fifteen free classics from [Project Gutenberg](https://www.gutenberg.org) and two audiobooks from [LibriVox](https://librivox.org), with the reading times, highlights and ratings of someone who uses Shelfmark every day. It is on the [pictures for the App Store](../mobile/store) and on the server that Apple signs in to when it reviews the iPhone app.

`books.json` lists the books and what happened to them. `fill.py` downloads them and fills an empty library:

```sh
python3 demo/fill.py fetch demo-files
SHELFMARK_PASSWORD=… python3 demo/fill.py fill demo-files http://localhost:8080
```

The server needs `SHELFMARK_MEDIA_ROOTS=demo-files/audiobooks` for the audiobooks. A library that has books already stays as it is.

## Demo server

The `demo` workflow puts the latest release and the books into the image `ghcr.io/orellbuehler/shelfmark:demo`. It only runs by hand under *Actions*, because the server that Apple's reviewers use takes every new image by itself and has to stay as it is during a review. It needs no volumes:

```sh
docker run -p 127.0.0.1:8080:8080 -e SHELFMARK_ADMIN_USER=reviewer -e SHELFMARK_PASSWORD=… ghcr.io/orellbuehler/shelfmark:demo
```

Every start begins with a new library, so a restart undoes whatever visitors changed and moves the reading times up to today. The server stops by itself after a week for that reason. Run it with a restart policy, such as `--restart unless-stopped`.
