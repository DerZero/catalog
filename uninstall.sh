#!/bin/bash

echo "Uninstalling Catalog File Manager..."

sudo rm -f /usr/local/bin/catalog
sudo rm -f /usr/share/icons/hicolor/*/apps/catalog.png
sudo rm -f /usr/share/applications/catalog.desktop

sudo gtk-update-icon-cache -f /usr/share/icons/hicolor/ || true

echo "Uninstallation complete!"
