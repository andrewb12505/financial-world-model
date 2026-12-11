# Exchange image (docs/technical.md §6): distroless Node, non-root, no
# shell. Install scripts stay disabled (.npmrc ignore-scripts=true).
#
# Base images are pinned by digest; bump them deliberately.

# --- build -----------------------------------------------------------------
FROM node:24-trixie-slim@sha256:dba4ec110a0d6a2f5c030319586a231e634325e344b80577e25f9cbf303aa6f7 AS build
WORKDIR /app
COPY package.json package-lock.json .npmrc ./
RUN npm ci
COPY tsconfig.json ./
COPY src ./src
# Compile, drop compiled tests, then keep production dependencies only.
RUN npm run build && rm -f dist/*.test.js dist/*.test.js.map && npm prune --omit=dev

# --- runtime ---------------------------------------------------------------
FROM gcr.io/distroless/nodejs24-debian13:nonroot@sha256:5fdb66b60fd1637afb585b529db7d4a3c58df77d6deecae93e6fb918844497fe
WORKDIR /app
COPY --from=build /app/package.json ./
COPY --from=build /app/node_modules ./node_modules
COPY --from=build /app/dist ./dist
USER nonroot
# 8080: operator admin (publish to host loopback only).
# 8081: engine ingestion (internal network only; never publish).
EXPOSE 8080 8081
CMD ["dist/server.js"]
