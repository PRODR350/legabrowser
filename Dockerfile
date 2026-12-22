FROM rust:1-slim-bookworm AS build
# La lecture des RAR compile la bibliothèque UnRAR, écrite en C++.
RUN apt-get update && apt-get install -y --no-install-recommends g++
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY server server
# Le manifeste de l'application Windows fait partie du workspace ; elle n'est pas compilée ici.
COPY desktop desktop
ARG LEGABROWSER_VERSION=Développement
ENV LEGABROWSER_VERSION=${LEGABROWSER_VERSION}
RUN cargo build --release --locked -p legasplice-server

FROM debian:bookworm-slim
# ffmpeg répare les samples que le décodeur intégré ne sait pas lire.
RUN apt-get update && apt-get install -y --no-install-recommends ffmpeg && rm -rf /var/lib/apt/lists/*
# Le serveur tourne en root pour écrire les packs importés dans /library, quel qu'en soit le propriétaire.
RUN mkdir -p /data /library
COPY --from=build /src/target/release/legasplice-server /usr/local/bin/legasplice-server
ENV LS_BIND=0.0.0.0:8787 LS_LIBRARY_DIR=/library LS_DATA_DIR=/data
VOLUME /data
EXPOSE 8787
HEALTHCHECK --interval=30s --timeout=3s CMD bash -c 'exec 3<>/dev/tcp/127.0.0.1/8787'
ENTRYPOINT ["legasplice-server"]
