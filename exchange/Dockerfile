# Exchange image (technical_document.md §6): distroless Node, non-root, no
# shell. Install scripts stay disabled (.npmrc ignore-scripts=true).
#
# Base images are pinned by digest; bump them deliberately.

# --- build -----------------------------------------------------------------
FROM node:22-trixie-slim@sha256:8aab0e10f343ab58893adc2250a47ec2bd1d3bf0d255e2d971a3045abbaea4e1 AS build
WORKDIR /app
COPY package.json package-lock.json .npmrc ./
RUN npm ci
COPY tsconfig.json ./
COPY src ./src
# Compile, drop compiled tests, then keep production dependencies only.
RUN npm run build && rm -f dist/*.test.js dist/*.test.js.map && npm prune --omit=dev

# --- runtime ---------------------------------------------------------------
FROM gcr.io/distroless/nodejs22-debian13:nonroot@sha256:985b7a195968208e02e7af9713e0941b395b71a0cc861f218991076a73a28533
WORKDIR /app
COPY --from=build /app/package.json ./
COPY --from=build /app/node_modules ./node_modules
COPY --from=build /app/dist ./dist
USER nonroot
# 8080: operator admin (publish to host loopback only).
# 8081: engine ingestion (internal network only; never publish).
EXPOSE 8080 8081
CMD ["dist/server.js"]
