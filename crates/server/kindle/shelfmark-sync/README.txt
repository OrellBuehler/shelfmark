Shelfmark sync for jailbroken Kindles (KUAL extension)

1. Copy the folder "shelfmark-sync" into the "extensions" folder of the Kindle.
2. Open KUAL, then Shelfmark > Sync now, or Start automatic sync.

Books arrive in documents/Shelfmark. Automatic sync runs whenever Wi-Fi connects
and every 30 minutes while the Kindle is awake, until the Kindle restarts.

The file "config" holds the server address and this device's token. Set
INSECURE=1 only if the Kindle does not trust the server's certificate.
What happened is written to sync.log in this folder.
