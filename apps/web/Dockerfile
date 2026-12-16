# syntax=docker.io/docker/dockerfile:1

# ============================================
# Stage 1: Dependencies
# ============================================
FROM node:24-alpine AS deps

RUN apk add --no-cache libc6-compat
WORKDIR /app

COPY package.json pnpm-lock.yaml ./
# pnpm 12 reads allowBuilds / minimumReleaseAgeExclude from this file during the frozen install.
COPY pnpm-workspace.yaml ./
COPY --from=editor-prose / /packages/editor-prose
RUN corepack enable pnpm && pnpm install --frozen-lockfile

# ============================================
# Stage 2: Build
# ============================================
FROM node:24-alpine AS builder

WORKDIR /app
COPY --from=deps /app/node_modules ./node_modules
COPY --from=editor-prose / /packages/editor-prose
COPY . .

# Default to the runtime REST API; local-test explicitly passes an empty value for its proxy.
ARG PUBLIC_BACKUP_API_URL=runtime
ENV PUBLIC_BACKUP_API_URL=${PUBLIC_BACKUP_API_URL}

RUN corepack enable pnpm && pnpm run build

# ============================================
# Stage 3: Production (nginx + runtime config)
# ============================================
FROM nginx:1.30-alpine AS runner

COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=builder /app/dist /usr/share/nginx/html
COPY entrypoint.sh /entrypoint.sh
RUN chmod +x /entrypoint.sh

EXPOSE 80

ENTRYPOINT ["/entrypoint.sh"]
