FROM docker.io/library/nginx:1.30.8-alpine@sha256:8eb04fe3b385090e9aa02961f77398ad09b6bf33ab07f6669a5bb7acce22c0d3

# The pinned base image digest predates Alpine security fixes for busybox,
# openssl and libxml2; apply the repository's current security updates at
# build time without changing the pinned nginx tag.
RUN apk upgrade --no-cache

ENV ARIMA_API_UPSTREAM=http://arima-api.railway.internal:10000

COPY web/index.html web/app.js web/styles.css /usr/share/nginx/html/app/
COPY web/nginx.conf.template /etc/nginx/templates/default.conf.template

# The template is rendered into /etc/nginx/conf.d/default.conf at container start.
RUN rm -f /etc/nginx/conf.d/default.conf

EXPOSE 8080
