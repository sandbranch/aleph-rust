# Where the Linux program is built: a system old enough that what is built on it starts on Debian 12 and Ubuntu 22.04.
FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
# GCC 13 for its libstdc++, which ONNX Runtime asks for and which is linked in. The X keyboard libraries go into the AppImage.
# Its archive's key, as Launchpad names it: C8EC952E2A0E1FBDC5090F6A2C277A0A352154E5.
COPY toolchain.asc /etc/apt/keyrings/toolchain.asc
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl git \
 && echo "deb [signed-by=/etc/apt/keyrings/toolchain.asc] https://ppa.launchpadcontent.net/ubuntu-toolchain-r/test/ubuntu jammy main" > /etc/apt/sources.list.d/toolchain.list \
 && apt-get update \
 && apt-get install -y --no-install-recommends gcc-13 g++-13 cmake make dpkg-dev fakeroot file desktop-file-utils \
      libxkbcommon0 libxkbcommon-x11-0 libxcb-xkb1 \
 && for t in gcc g++; do ln -sf $t-13 /usr/bin/$t; done && ln -sf gcc /usr/bin/cc && ln -sf g++ /usr/bin/c++
ENV RUSTUP_HOME=/opt/rustup PATH=/opt/cargo/bin:$PATH
RUN curl -fsSL --retry 8 https://sh.rustup.rs | CARGO_HOME=/opt/cargo sh -s -- -y --profile minimal --default-toolchain 1.93
COPY isoc23.c /opt/isoc23.c
RUN gcc -O2 -c /opt/isoc23.c -o /opt/isoc23.o
# What an AppImage is made with, each checked against its known sum.
RUN mkdir /opt/appimage && cd /opt/appimage \
 && curl -fsSL --retry 8 -o tool https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
 && curl -fsSL --retry 8 -o runtime https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
 && echo "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0  tool" | sha256sum -c \
 && echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  runtime" | sha256sum -c \
 && chmod 755 tool
