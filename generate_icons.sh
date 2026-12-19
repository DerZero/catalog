#!/bin/bash

# Создаём директорию для иконок
mkdir -p assets/icons

# Размеры для Linux (hicolor theme)
sizes=(16 22 24 32 48 64 128 256)

for size in "${sizes[@]}"; do
    echo "Generating ${size}x${size} icon..."
    rsvg-convert -w $size -h $size assets/catalog.svg > assets/icons/catalog_${size}x${size}.png
done

# Создаём иконку для .desktop файла (обычно 256x256)
cp assets/icons/catalog_256x256.png assets/icons/catalog.png

echo "Icons generated in assets/icons/"
