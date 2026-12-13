#!/bin/sh
DIR="$(cd "$(dirname "$0")/.." && pwd)"
SERVER=
TOKEN=
INSECURE=0
[ -f "$DIR/config" ] && . "$DIR/config"
DOCS="${SHELFMARK_DOCS:-/mnt/us/documents/Shelfmark}"
THUMBS="${SHELFMARK_THUMBS:-/mnt/us/system/thumbnails}"
LOG="$DIR/sync.log"
LOCK="$DIR/sync.lock"
LIST="$DIR/pending.txt"
SHOW="$1"

say() {
	echo "$(date '+%Y-%m-%d %H:%M:%S') $*" >>"$LOG"
	if [ "$SHOW" = menu ] && command -v eips >/dev/null 2>&1; then
		eips 1 1 "Shelfmark: $*                              " >/dev/null 2>&1
	fi
}

api() {
	if [ "$INSECURE" = 1 ]; then
		curl -k -sS -f --connect-timeout 20 -H "Authorization: Bearer $TOKEN" -H "X-Shelfmark: 1" "$@"
	else
		curl -sS -f --connect-timeout 20 -H "Authorization: Bearer $TOKEN" -H "X-Shelfmark: 1" "$@"
	fi
}

if ! mkdir "$LOCK" 2>/dev/null; then
	other="$(cat "$LOCK/pid" 2>/dev/null)"
	if [ -n "$other" ] && kill -0 "$other" 2>/dev/null; then
		exit 0
	fi
	rm -rf "$LOCK"
	mkdir "$LOCK" || exit 1
fi
echo $$ >"$LOCK/pid"
trap 'rm -rf "$LOCK" "$LIST"' EXIT
trap 'exit 1' INT TERM

if [ -f "$LOG" ] && [ "$(wc -l <"$LOG")" -gt 400 ]; then
	tail -n 200 "$LOG" >"$LOG.tmp" && mv "$LOG.tmp" "$LOG"
fi

if [ -z "$SERVER" ] || [ -z "$TOKEN" ]; then
	say "the config file needs SERVER and TOKEN"
	exit 1
fi
SERVER="${SERVER%/}"

if ! api -o "$LIST" "$SERVER/api/device/pending" 2>>"$LOG"; then
	say "could not reach $SERVER"
	exit 1
fi

mkdir -p "$DOCS"
TAB="$(printf '\t')"
received=0
failed=0
while IFS="$TAB" read -r id uuid name; do
	case "$id" in
	"" | *[!0-9]*) continue ;;
	esac
	case "$name" in
	"" | .* | */*) name="book-$id.azw3" ;;
	esac
	part="$DOCS/.shelfmark-$id.part"
	if api --max-time 3600 -o "$part" "$SERVER/api/device/books/$id/file" 2>>"$LOG" && [ -s "$part" ]; then
		mv "$part" "$DOCS/$name"
		case "$uuid" in
		- | "" | *[!0-9A-Za-z-]*) ;;
		*)
			if [ -d "$THUMBS" ]; then
				thumb="$THUMBS/thumbnail_${uuid}_EBOK_portrait.jpg"
				api -o "$thumb" "$SERVER/api/device/books/$id/thumbnail" 2>/dev/null || rm -f "$thumb"
			fi
			;;
		esac
		api -X POST -o /dev/null "$SERVER/api/device/books/$id/done" 2>>"$LOG" ||
			say "could not confirm $name"
		received=$((received + 1))
		say "received $name"
	else
		rm -f "$part"
		failed=$((failed + 1))
		say "could not download $name"
	fi
done <"$LIST"

if [ "$received" -gt 0 ] || [ "$failed" -gt 0 ] || [ "$SHOW" = menu ]; then
	say "$received new, $failed failed"
fi
[ "$failed" -eq 0 ]
