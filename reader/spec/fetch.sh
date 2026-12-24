#!/bin/sh
set -eu
cd "$(dirname "$0")"
commit=eb2a2eb0ba49c3dc9885c825739bd6315b49587f
[ "$(git -C epub-tests rev-parse HEAD 2>/dev/null)" = "$commit" ] && exit
rm -rf epub-tests
git init -q epub-tests
git -C epub-tests fetch -q --depth 1 https://github.com/w3c/epub-tests "$commit"
git -C epub-tests -c advice.detachedHead=false checkout -q FETCH_HEAD
