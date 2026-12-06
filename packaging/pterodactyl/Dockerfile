# Emerald sync server image, for Pterodactyl (as the egg's Docker image) and plain Docker.
# Build it next to the server .deb from a release:
#   curl -fLO https://github.com/Galitube-Developement/Emerald/releases/latest/download/Emerald-Server_Linux_x64.deb
#   docker build -f packaging/pterodactyl/Dockerfile -t emerald-server .
FROM debian:bookworm-slim
COPY Emerald-Server_Linux_x64.deb /tmp/emerald-server.deb
# The server needs nothing beyond the C library, so dpkg alone installs it.
RUN dpkg -i /tmp/emerald-server.deb \
 && rm /tmp/emerald-server.deb \
 && useradd -m -d /home/container -s /bin/bash container
COPY packaging/pterodactyl/entrypoint.sh /entrypoint.sh
RUN chmod 755 /entrypoint.sh
USER container
ENV USER=container HOME=/home/container
WORKDIR /home/container
EXPOSE 7878
CMD ["/bin/bash", "/entrypoint.sh"]
