# Image du serveur dédié Ferrocube (aucune ressource Mojang, serveur sans GPU).
# Construction depuis la racine du dépôt :  docker build -f deploy/docker/Dockerfile -t ferrocube-server .
FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p voxel-server

FROM debian:bookworm-slim
RUN useradd --create-home --uid 1000 ferrocube
COPY --from=build /src/target/release/ferrocube-server /usr/local/bin/ferrocube-server
USER ferrocube
WORKDIR /data
# Le conteneur doit écouter sur toutes les interfaces : bind=0.0.0.0 est forcé au premier lancement.
RUN printf 'bind=0.0.0.0\nserver-port=25575\n' > /data/server.properties
EXPOSE 25575/tcp
VOLUME ["/data"]
ENTRYPOINT ["ferrocube-server", "--dir", "/data"]
