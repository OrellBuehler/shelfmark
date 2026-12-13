#!/bin/sh
DIR="$(cd "$(dirname "$0")/.." && pwd)"
PIDS="$DIR/daemon.pid"
LOG="$DIR/sync.log"
EVERY="${SHELFMARK_EVERY:-1800}"

running() {
	[ -f "$PIDS" ] || return 1
	read -r main <"$PIDS"
	[ -n "$main" ] && kill -0 "$main" 2>/dev/null
}

note() {
	echo "$(date '+%Y-%m-%d %H:%M:%S') $*" >>"$LOG"
	command -v eips >/dev/null 2>&1 && eips 1 1 "Shelfmark: $*                    " >/dev/null 2>&1
}

case "$1" in
start)
	if running; then
		note "automatic sync is already on"
		exit 0
	fi
	"$0" run >/dev/null 2>&1 &
	note "automatic sync is on"
	;;
stop)
	if [ -f "$PIDS" ]; then
		while read -r pid; do
			[ -n "$pid" ] && kill "$pid" 2>/dev/null
		done <"$PIDS"
		rm -f "$PIDS"
	fi
	note "automatic sync is off"
	;;
run)
	echo $$ >"$PIDS"
	trap 'rm -f "$PIDS"; exit 0' INT TERM
	"$DIR/bin/sync.sh"
	if command -v lipc-wait-event >/dev/null 2>&1; then
		(
			lipc-wait-event -m com.lab126.wifid cmConnected 2>/dev/null |
				while read -r _; do
					sleep 5
					"$DIR/bin/sync.sh"
				done
		) &
		echo $! >>"$PIDS"
	fi
	while :; do
		sleep "$EVERY" &
		wait $!
		"$DIR/bin/sync.sh"
	done
	;;
*)
	echo "usage: $0 start|stop" >&2
	exit 2
	;;
esac
