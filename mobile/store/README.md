# Pictures for the App Store

The `app-store` workflow makes them. On a Mac, it starts the server with the [demo library](../../demo), opens the app on the largest iPhone and takes a picture of each screen (`StoreTests.swift`). Then `pictures.py` puts the screens on the shelf with their headlines. The artifact `app-store-pictures` holds what goes to App Store Connect:

- `1-…` to `7-…`: the screenshots, 1320 × 2868
- `header.png`: the top of the product page, 3840 × 1646
- `search.png`: the search results, 3840 × 2560

It runs for pull requests that change the demo library, the test or this folder, and by hand under *Actions*.

To change a headline, the order or the books on the shelf, edit `pictures.py` and draw the pictures again from the artifact `app-store-screens`, without a Mac:

```sh
bun install
python3 mobile/store/pictures.py app-store-screens pictures
```

This needs Chrome and ImageMagick.

The texts are in [ios.md](ios.md).
