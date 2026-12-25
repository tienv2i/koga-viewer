# Benchmark & Sample Image Generator

Thư mục này chứa script và ảnh mẫu phục vụ đo hiệu năng giải mã, tiled LOD và cuộn/zoom ảnh khổ lớn của `photon-image-viewer`.

## Tạo ảnh qua `xtask`

```sh
# Mặc định (512, 1k, 2k, 4k, 8k, 16k; cả landscape và portrait; PNG/JPG/WebP)
cargo xtask benchmark create-sample-image

# Tuỳ chỉnh kích thước, hướng và định dạng
cargo xtask benchmark create-sample-image \
  --out-dir benchmark/samples \
  --presets 512,1k,4k,8k,16k \
  --orientations both \
  --formats png,jpg,webp,tiff,avif,heic,icns,ico \
  --pattern grid \
  --quality 90

# Tạo ảnh kích thước tuỳ chọn
cargo xtask benchmark create-sample-image \
  --width 6000 --height 4000 --formats png,jpg,webp --out-dir benchmark/samples
```

Hoặc chạy trực tiếp script dựng sẵn bộ ảnh đa dạng từ `512` tới `16K` (ngang & dọc):

```sh
./benchmark/create_samples.sh
```

## Chạy benchmark mở ảnh

```sh
cargo run --release -p photon-image-viewer -- --bench-exit benchmark/samples/sample_16k_landscape_15360x8640.png
```
