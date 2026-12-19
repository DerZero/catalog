#!/bin/bash

set -e

echo "Installing Catalog File Manager..."

# Компиляция
echo "Building release version..."
cargo build --release

# Создание директорий
echo "Creating directories..."
sudo mkdir -p /usr/local/bin
sudo mkdir -p /usr/share/icons/hicolor/16x16/apps
sudo mkdir -p /usr/share/icons/hicolor/22x22/apps
sudo mkdir -p /usr/share/icons/hicolor/24x24/apps
sudo mkdir -p /usr/share/icons/hicolor/32x32/apps
sudo mkdir -p /usr/share/icons/hicolor/48x48/apps
sudo mkdir -p /usr/share/icons/hicolor/64x64/apps
sudo mkdir -p /usr/share/icons/hicolor/128x128/apps
sudo mkdir -p /usr/share/icons/hicolor/256x256/apps
sudo mkdir -p /usr/share/applications

# Копирование бинарника
echo "Installing binary..."
sudo cp target/release/catalog /usr/local/bin/
sudo chmod +x /usr/local/bin/catalog

# Копирование иконок
echo "Installing icons..."
sudo cp assets/icons/catalog_16x16.png /usr/share/icons/hicolor/16x16/apps/catalog.png
sudo cp assets/icons/catalog_22x22.png /usr/share/icons/hicolor/22x22/apps/catalog.png
sudo cp assets/icons/catalog_24x24.png /usr/share/icons/hicolor/24x24/apps/catalog.png
sudo cp assets/icons/catalog_32x32.png /usr/share/icons/hicolor/32x32/apps/catalog.png
sudo cp assets/icons/catalog_48x48.png /usr/share/icons/hicolor/48x48/apps/catalog.png
sudo cp assets/icons/catalog_64x64.png /usr/share/icons/hicolor/64x64/apps/catalog.png
sudo cp assets/icons/catalog_128x128.png /usr/share/icons/hicolor/128x128/apps/catalog.png
sudo cp assets/icons/catalog_256x256.png /usr/share/icons/hicolor/256x256/apps/catalog.png

# Обновление кэша иконок
echo "Updating icon cache..."
sudo gtk-update-icon-cache -f /usr/share/icons/hicolor/ || true

# Копирование .desktop файла
echo "Installing desktop entry..."
sudo cp catalog.desktop /usr/share/applications/
sudo chmod 644 /usr/share/applications/catalog.desktop

echo ""
echo "Installation complete!"
echo "You can now find 'Catalog' in your application menu."
echo "Or run it from terminal: catalog"
