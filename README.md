# 🔥 INFERNO USB Forge

**Professional bootable USB creator for Linux — native desktop app powered by Tauri (Rust + React)**

---

## ✨ Features

| Feature | Details |
|---------|---------|
| 🔥 ISO Flashing | DD-level raw write, verified with SHA-256 |
| 📀 Multi-Boot | Ventoy integration — drop multiple ISOs |
| 🔒 LUKS Encryption | Encrypt persistence partition |
| 🩺 S.M.A.R.T. Health | Real-time drive diagnostics via smartctl |
| 🔑 Hash Verification | MD5, SHA-1, SHA-256, SHA-512, BLAKE3 |
| 🛠 Drive Tools | Clone, backup, restore, secure wipe, benchmark |
| 🌐 Arabic + English | Full RTL support with Cairo font |
| 🎨 4 Themes | Inferno Cyan, Midnight Violet, Matrix Green, Amber |
| 📦 Linux Native | Distributes as .deb and AppImage |

---

## 🚀 Quick Start

### 1. Install system dependencies
```bash
chmod +x install-deps.sh && ./install-deps.sh
```

### 2. Development mode
```bash
npm install && npm run tauri:dev
```

### 3. Build packages
```bash
./build-packages.sh       # .deb + AppImage
./build-packages.sh deb   # .deb only
./build-packages.sh appimage  # AppImage only
```

---

## 📦 Installing

```bash
# .deb
sudo dpkg -i dist-packages/inferno-usb-forge_1.0.0_amd64.deb

# AppImage
chmod +x dist-packages/*.AppImage && ./dist-packages/*.AppImage
```

---

## 🔧 System Requirements

| Dependency | Purpose | Required |
|-----------|---------|----------|
| lsblk (util-linux) | USB device detection | Required |
| dd (coreutils) | Write ISO to device | Required |
| udisksctl (udisks2) | Safe mount/unmount | Recommended |
| smartctl (smartmontools) | Drive health | Optional |
| b3sum | BLAKE3 hashing | Optional |
| ventoy | Multi-boot install | Optional |

---

## ⚠️ Safety Features

- Checks target device is marked REMOVABLE before writing
- Confirmation dialog before destructive operations
- Post-write SHA-256 verification enabled by default
- Auto-eject on completion

---

## 📄 License

GNU General Public License v3.0

*Forged with Rust + React for the Linux community.*
