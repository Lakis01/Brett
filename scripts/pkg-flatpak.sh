#!/bin/bash

# RUN THIS SCRIPT FROM THE PROJECT'S ROOT DIRECTORY WITHOUT ARGUMENTS

PKG_NAME="com.lakis01.brett"

set -e
trap 'echo "Something went wrong. Exiting..."' ERR
echo "Let's create a FlatPak package!"

echo "Checking that your correctly started this script from the project root."
[ "$(basename "$PWD")" = "Brett" ]

mkdir -p tmp
mkdir -p target
cp ./assets/brett.png "./tmp/$PKG_NAME.png"
cp ./assets/brett_flatpak.desktop "./tmp/$PKG_NAME.desktop"
cp ./assets/brett_flatpak.appdata.xml "./tmp/$PKG_NAME.metainfo.xml"

echo "Checking whether FlatPak is installed. Version:"
flatpak --version

echo "Adding FlatPak remote."
flatpak remote-add --if-not-exists --user flathub https://flathub.org/repo/flathub.flatpakrepo

echo "Installing Sdk and Platform"
flatpak install --user flathub \
  org.freedesktop.Platform//26.08 \
  org.freedesktop.Sdk//26.08 \
  org.freedesktop.Sdk.Extension.rust-stable//26.08 --noninteractive

echo "Running cargo vendor"
[ -f Cargo.lock ] || cargo generate-lockfile
cargo vendor --locked vendor > ./tmp/flatpak-cargo-config.toml

echo "Invoking flatpak-builder"
flatpak-builder --force-clean --repo=./tmp/repo build-dir "./packaging/flatpak/$PKG_NAME.yml"

echo "Invoking flatpak for bundling"
flatpak build-bundle ./tmp/repo ./brett.flatpak "$PKG_NAME"

echo "!!! SUCCESS !!!"
echo "See brett.flatpak"
