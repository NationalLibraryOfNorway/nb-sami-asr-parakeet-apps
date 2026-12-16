# The launcher, application and private shared libraries must share the same
# glibc baseline. The CI runner's OS only supplies Docker and the test harness.
FROM ubuntu:22.04
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    ca-certificates git python3 build-essential cmake pkg-config binutils dpkg-dev \
    libgtk-3-dev libwebkit2gtk-4.1-dev libasound2-dev libxdo-dev libglib2.0-bin \
    gsettings-desktop-schemas librsvg2-common libasound2-data dconf-gsettings-backend \
    fonts-dejavu-core libegl-mesa0 libgl1-mesa-dri libgles2
ENV PATH="/opt/rust/bin:${PATH}" HOME=/tmp
WORKDIR /work
