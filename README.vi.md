# BongoDJ

[English](README.md) | **Tiếng Việt**

Overlay OBS: mèo Bongo đánh DJ theo bàn **Pioneer DDJ-FLX4** (chạy song song với rekordbox).

## Dùng

0. Tải `bongodj.exe` mới nhất ở [Releases](https://github.com/renoloty/BongoDJ/releases/latest).
1. Cắm DDJ-FLX4. Mở rekordbox như bình thường. Mở trước hay sau `bongodj.exe` đều được.
2. Chạy `bongodj.exe` (một file, không cần cài, để ở đâu cũng được). Cửa sổ **BongoDJ** mở ra (không kèm cửa sổ console): chọn nhân vật, nền trắng, kiểu gật gù, nguồn âm thanh và sao chép URL OBS ngay trong app. Góc trên bên phải hiện trạng thái bàn DJ và cổng. Nếu cổng bận, app hiện **Thử lại** / **Thoát** thay vì tự tắt.
3. Trong OBS: **Sources → + → Browser**
   - URL: `http://127.0.0.1:7777/overlay` (bấm **Sao chép** trong app)
   - Width × Height: `1600 × 900` (hoặc `800 × 450`)
   - Nền trong suốt sẵn, không cần Custom CSS hay chroma key.
4. Đóng cửa sổ app = tắt app (MIDI/audio/HTTP dừng theo). Thu nhỏ thì overlay vẫn chạy. Muốn chạy kiểu console như trước (in `MIDI connected: DDJ-FLX4`, tự thoát khi hết `--replay`) thì thêm `--no-gui`.

Cài đặt được lưu ở `%APPDATA%\BongoDJ\settings.json` (thứ tự ưu tiên: mặc định < file < cờ dòng lệnh). Đổi trong cửa sổ app, `/setup` hay `/api/settings` đều tự ghi lại sau 0,5 giây.

**Ngôn ngữ:** mặc định tiếng Anh. Bấm **EN / VI** ở góc trên bên phải (trong app hoặc trên `/setup`) để đổi, app nhớ lựa chọn.

**Cập nhật:** app tự kiểm tra bản mới khi mở. Có bản mới thì thẻ **Cập nhật** hiện lên đầu cột phải: bấm nút cài, app tải về, kiểm tra SHA-256, thay file exe rồi tự mở lại. Cài đặt được giữ nguyên.

Mèo chỉ phản ứng với: jog (chạm / xoay, 2 deck), 8 pad mỗi deck, Play, Cue, EQ Hi/Mid/Low, Filter.
Khi mất kết nối với app, mèo nhắm mắt.

## Tuỳ chọn

| Cách dùng | Tác dụng |
|---|---|
| `…/overlay?debug=1` | Hiện trạng thái kết nối, FPS, pose, event cuối |
| `…/overlay?bg=%23e8e8e8` | Tô nền để xem thử (đừng dùng trong OBS) |
| `http://127.0.0.1:7777/setup` | **Màn Setup**: xem trước overlay, chọn nền **Tắt / Card / Sticker** (đổi ngay, không cần Refresh), sao chép URL cho OBS, mục Chẩn đoán MIDI. `/monitor` mở cùng trang này |
| `bongodj.exe --white --white-style card` | Mở app với nền trắng bật sẵn (`card` = card bo góc, `sticker` = ôm theo hình, mặc định `sticker`) |
| `…/overlay?white=card` / `sticker` / `1` / `0` | Ghim nền cho riêng source đó, bỏ qua nút trên Monitor (`1` = bật, kiểu theo Monitor) |
| `bongodj.exe --head music --music-strength 1.5` | Mở app với mèo gật theo nhạc, độ nhạy 150% (`--idle-strength` cho gật thường; 0–3, 1 = 100%). Chỉnh trực tiếp bằng thanh trượt trong thẻ **Gật gù** của app hoặc trên `/setup` |
| `bongodj.exe --skin miku` | Mở app với nhân vật **Miku** (`default` Bongo Cat, `miku`, `hutao` Hu Tao, `cheems` Cheems). Chọn trực tiếp trong thẻ **Nhân vật** của app hoặc trên `/setup` |
| `…/overlay?skin=hutao` | Ghim nhân vật cho riêng source đó, bỏ qua lựa chọn trong app / Setup |
| `bongodj.exe --lang vi` | Mở app bằng tiếng Việt (`en` hoặc `vi`) |
| `bongodj.exe --no-gui` | Chạy kiểu console như trước, không mở cửa sổ (dùng cho `--record`, `--replay`, script) |
| `bongodj.exe --config <file.json>` | Cờ ẩn: đổi chỗ lưu cài đặt (mặc định `%APPDATA%\BongoDJ\settings.json`) |
| `bongodj.exe --port 7790` | Đổi cổng (khi 7777 bị chiếm). Nhớ đổi URL trong OBS theo |
| `bongodj.exe --list` | Liệt kê cổng MIDI đang thấy |
| `bongodj.exe --record x.jsonl` | Ghi lại phiên chơi |
| `bongodj.exe --replay x.jsonl --loop` | Phát lại bản ghi, không cần bàn |
| `bongodj.exe --root <thư mục repo>` | Dev: đọc `web/` + `skins/` từ đĩa thay cho bản nhúng trong exe |

## Chọn nhân vật

Có 4 nhân vật: **Bongo Cat** (`default`), **Miku** (`miku`), **Hu Tao** (`hutao`), **Cheems** (`cheems`). Chọn trong thẻ **Nhân vật** của cửa sổ app (hoặc trên `/setup`; overlay đổi ngay, không cần Refresh) hay mở app bằng `--skin <id>`. Skin nhân vật trong `skins/<id>/` chỉ chứa ảnh khác bản `default` và kế thừa phần còn lại qua `skin.json` (`extends`/`files`); chi tiết ở [CONTRACTS.md](CONTRACTS.md) mục 5.

## Lỗi thường gặp

- **Theo nhạc mà mèo không gật, BPM trống:** nếu rekordbox phát qua **ASIO4ALL** thì Windows không thu lại được (loopback im lặng). Trong thẻ Mèo chọn nguồn ở nhóm **Thiết bị thu** (micro nghe loa, hoặc cáp ảo VB-Cable/VoiceMeeter gộp vào ASIO4ALL). Micro im lặng: Windows Settings > Privacy > Microphone, cho phép app desktop.

- **`waiting for device (DDJ-FLX4)` mãi:** bàn chưa cắm hoặc chưa nhận driver. Chạy `bongodj.exe --list` để xem tên cổng.
- **Báo lỗi cổng 7777:** đang có một `bongodj.exe` khác chạy (xem Task Manager), hoặc dùng `--port`. Cửa sổ app sẽ báo **Cổng 7777 đang bận** kèm nút **Thử lại** / **Thoát**; đóng app cũ rồi bấm **Thử lại**.
- **OBS không hiện gì:** app chưa chạy. Bật app lên, khoảng 10 giây sau overlay tự hiện (đã thử với OBS 33). Nếu vẫn không hiện thì bấm **Refresh** trên source.

## Build (dev)

```powershell
cd helper
cargo build --release
```
Cần Rust `stable-x86_64-pc-windows-gnu` và GCC của MinGW-w64 (vd. WinLibs) trong `PATH`.

`build.rs` nhúng `web/overlay`, `web/monitor` và cả thư mục `skins/` (mọi nhân vật) vào exe (bỏ qua file/thư mục bắt đầu bằng `_`/`.` và README).
Sửa art hoặc JS xong phải build lại exe thì bản một file mới có thay đổi.

Định dạng event và `skin.json`: xem [CONTRACTS.md](CONTRACTS.md).
