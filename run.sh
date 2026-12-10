#!/bin/sh
# preview: http://127.0.0.1:8080
# Serve the Novelist app for preview.
set -eu

cd "$(dirname "$0")/app"
exec trunk serve --address 127.0.0.1 --port 8080
