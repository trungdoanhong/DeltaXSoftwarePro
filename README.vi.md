<div align="center">

# Delta X Software Pro

**Kết nối, điều khiển và lập trình robot Delta X — cắm vào, bấm Connect là dùng được; công cụ nâng cao luôn sẵn khi cần.**

macOS · Windows · Linux &nbsp;|&nbsp; **Tiếng Việt** · [English](README.md)

</div>

> **Bản beta.** Delta X Software Pro dùng Tauri 2, Rust và React.
> Xem [nhật ký kiểm tra phần cứng](docs/hardware-checklist.md) để biết các phép thử đã ghi nhận.
> Với chuyển động chưa được thử trên máy thật, hãy giữ công tắc nguồn trong tầm tay.
>
> [Hướng dẫn sử dụng](docs/user-guide.md) · [Hướng dẫn cho lập trình viên](CONTRIBUTING.md) (tiếng Anh)

## Phần mềm làm được gì

**Hai lần bấm là dùng được**
- Màn hình đầu liệt kê thiết bị đang cắm và cho biết đó là gì (robot Delta X, băng tải,
  encoder); chọn một thiết bị rồi bấm **Connect**. Chưa có thiết bị? Bấm **Try the simulator**
  (dùng thử bộ giả lập).
- Về gốc, jog theo bước hoặc giữ nút, đi tới toạ độ, bật tắt dụng cụ, đọc và đặt
  I/O — tất cả trong một bảng điều khiển dựng từ hồ sơ của chính thiết bị.
- Dạy điểm: lưu vị trí hiện tại của robot dưới một cái tên, rồi thêm lệnh đi tới điểm đó vào
  chương trình bằng một lần bấm. Khung Workspace vẽ dụng cụ và các điểm, nhìn từ trên và
  từ bên cạnh.
- Bảng kiểm an toàn hiện một lần trước khi nối robot thật đầu tiên, và giới hạn tốc độ tuỳ
  chọn (mặc định tắt) áp cho mọi chuyển động: jog, chương trình và AI.
- Thông báo lỗi bằng lời thường, kèm việc cần làm tiếp.

**Chương trình**
- Trình soạn GScript / G-code kiểm tra lỗi ngay khi gõ, gợi ý lệnh lấy từ bảng lệnh của thiết
  bị, danh sách lỗi, Run / Stop, kết quả chạy và bảng biến.
- Chạy được nhiều chương trình cùng lúc (mỗi robot một chương trình); các script của Delta X
  Software cũ là bộ kiểm tra tương thích (`fixtures/gscript/legacy-examples`).

**Vision**
- Khung **Vision** dựng một việc cho camera qua năm bước: Image, Parts, Calibration, Output,
  Run. Camera: USB hoặc camera của máy, file ảnh, và camera luyện tập không cần phần cứng.
- Dạy vật bằng cách kéo một khung quanh một vật mẫu; phần mềm tìm vật theo màu hoặc độ sáng
  và kích thước. Hiệu chuẩn bằng cách cho robot chạm các điểm, hoặc bằng bàn cờ in hay tờ
  hiệu chuẩn Delta X (camera nghiêng, ống kính góc rộng).
- Hoặc một chương trình bên ngoài tìm vật (mô hình YOLO, OpenCV, C#…): một máy chủ web nhỏ
  nhận từng ảnh và trả về các hộp (Delta X Detector API, hai yêu cầu HTTP). Phần mềm có thể
  tạo sẵn một đầu dò mẫu, tự chạy đầu dò sau khi người vận hành cho phép lệnh đó trên máy,
  hoặc dùng đầu dò chạy trên máy khác. Thư viện Python và script mẫu trong
  [`examples/detectors`](examples/detectors).
- Chương trình đọc vị trí vật theo toạ độ robot: `detect("job", "list")`,
  `readDetection("list", index, "P")`.

**Băng tải đang chạy**
- `SYNC (vx, vy, vz)` … `SYNC OFF` cho robot bám theo băng tải khi bơm keo, vẽ hoặc gắp; các
  lệnh di chuyển viết như thể vật đứng yên.
- Việc vision trên băng tải liệt kê mỗi vật một lần, kèm thời điểm chụp; `waitForPart` và
  `SYNC … AT` gắp vật khi nó đi qua. Băng tải được bám theo tốc độ đều đã biết hoặc theo
  encoder, và camera đo được vận tốc băng tải.
- Nhiều robot chia vật trên cùng một băng tải: mỗi việc vision có một bảng vật dùng chung, và
  robot giữ chỗ một vật trước khi đi gắp (`captureAndDetect`, `claimObject`,
  `completeObject`, `objectsInArea`…). Chương trình của Delta X Software 2 dùng các lệnh này
  và dạng `G01 … SYNC` chạy được; hướng dẫn sử dụng nêu những điều cần kiểm tra khi mang sang.

**Quy tắc an toàn nằm trong code**
- Mỗi thiết bị chỉ có một lệnh đang chờ trả lời; lệnh chuyển động không bao giờ bị gửi lại.
- Mất phản hồi thì thiết bị bị tạm giữ và cả cell báo lỗi: mọi thứ dừng, và chỉ người vận
  hành mới xoá được lỗi sau khi xác nhận đã an toàn.
- **DỪNG** (nút hoặc phím `Esc`) luôn hoạt động. Sau khi dừng, robot chỉ nhận lệnh hỏi cho
  tới khi người vận hành bấm **Về gốc**.
- Khi chương trình đang chạy thì không điều khiển tay được.

**Dữ liệu tự lưu**
- Một dự án là một thư mục gồm các file văn bản (thiết bị, chương trình, biến, bố cục), được
  ghi ngay khi bạn thay đổi.

**Điều khiển bằng AI (MCP)**
- Máy chủ MCP tích hợp (tuỳ chọn) cho trợ lý AI xem thiết bị, chương trình và nhật ký. AI chỉ
  được đọc cho tới khi bạn bật *Allow AI control*, không bao giờ tự xoá lỗi hay tự đổi quyền
  của mình, và mọi thao tác của AI đều hiện trong phần mềm.

**Ngôn ngữ**: tiếng Anh và tiếng Việt.

### Thiết bị trong bản này

| Thiết bị | Ghi chú |
|---|---|
| Delta X 2 | serial |
| Elbot | robot sáu trục, có giả lập và cấu hình serial |
| I/O Modbus | xem [cấu hình module](profiles/modbus-io.toml) |
| Nguồn hàn giả lập | tuỳ chọn để thử lỗi trong Weld, chỉ dùng trên giả lập |
| Delta X 3 (firmware dưới 2.0) | serial hoặc Ethernet |
| Delta X S V5 (D400, D600, D800) | serial; một số chi tiết là giả định (xem [`profiles/README.md`](profiles/README.md)) |
| Bo X Conveyor / X Encoder (firmware 2.1.1), Desktop Conveyor (1.1.3) | serial |
| Slider X | serial, thêm bằng tay (thiết bị không có lệnh nhận dạng) |
| Thiết bị khác giao tiếp bằng dòng văn bản | "Generic device": chỉ có console |
| Camera USB hoặc camera của máy | dùng cho Vision. Tính năng bám điện thoại hoạt động riêng |
| Camera công nghiệp GigE Vision hoặc USB3 Vision (Hikrobot, Basler …) | dùng cho vision, không cần phần mềm của hãng |

Mỗi dòng máy là một file dữ liệu trong [`profiles/`](profiles/), viết theo
<https://docs.deltaxrobot.com>; tài liệu trích ra và các điểm còn cần ghi lại từ máy thật nằm ở
[`docs/reference/devices/`](docs/reference/devices/README.md). Những gì đã thử trên máy thật nằm ở
[checklist phần cứng](docs/hardware-checklist.md).

### Phạm vi phiên bản

- Giả lập Elbot, phát lại 3D và dạy bằng điện thoại.
  [Weld, Paint và Print](plugins/README.md) được cài riêng. Weld chỉ chạy trên giả lập.
  Công cụ vẽ hỗ trợ SVG và DXF.
- [Vision Home Recovery](docs/vision-home-recovery/README.md) là thử nghiệm chỉ
  dành cho Elbot giả lập.

## Cài đặt

Tải bộ cài cho máy của bạn ở
[Releases](https://github.com/trungdoanhong/DeltaXSoftwarePro/releases):

| Hệ điều hành | File | Lần mở đầu tiên |
|---|---|---|
| Windows 10 / 11 (64-bit) | `…_x64-setup.exe` | Cài cho người dùng hiện tại, không cần quyền quản trị. Bộ cài chưa được ký số nên SmartScreen sẽ cảnh báo: bấm **More info → Run anyway**. |
| macOS 10.15 trở lên (Apple Silicon và Intel) | `….dmg` | Kéo app vào Applications. App chưa được Apple công chứng: lần đầu vào **System Settings → Privacy & Security → Open Anyway**. |
| Linux x64 | `….AppImage`, `.deb` hoặc `.rpm` | Chọn tệp có `amd64` hoặc `x86_64` trong tên. |
| Linux ARM64 | `….AppImage`, `.deb` hoặc `.rpm` | Với Pi chạy Raspberry Pi OS hoặc Debian 64 bit, chọn gói `arm64.deb`. |

Robot Delta X cắm USB sẽ hiện ra là một cổng serial. Nếu Windows chỉ thấy nó trong
*Other devices* mà không có cổng COM, hãy cài driver của chip USB-serial (thường là CH340) rồi
cắm lại.

App đã cài sẽ kiểm tra bản mới vài giây sau khi mở, và trong **Settings → About → Updates**.
Bản mới chỉ được báo, không tự cài; việc cài bị từ chối khi đang kết nối thiết bị hoặc đang
chạy chương trình. Ứng dụng kiểm tra bản phát hành được đánh dấu Latest trên
GitHub. Bản beta được phát hành theo cách này cũng có thể được đề xuất cập nhật.

## Dùng thử không cần phần cứng

- Trong phần mềm: chọn **Elbot** trong phần giả lập ở màn hình đầu rồi nhấn **Bắt đầu**.
- Từ terminal, chạy một thiết bị giả lập qua TCP hoặc cổng serial ảo rồi kết nối như thiết bị
  thật:

```bash
cargo run -p deltax-sim --bin dxsim -- --list
```

```bash
cargo run -p deltax-sim --bin dxsim -- --model delta-x-3 --tcp 127.0.0.1:8844
```

Bộ giả lập được viết từ tài liệu thiết bị, độc lập với phần giao thức của phần mềm (các giả
định được liệt kê trong [`crates/deltax-sim/ASSUMPTIONS.md`](crates/deltax-sim/ASSUMPTIONS.md)).

## Build từ mã nguồn

Làm theo [hướng dẫn thiết lập](docs/engineering/setup.md) để chuẩn bị Node 22.12+,
Rust stable, Tauri và các gói theo phiên bản đã khoá. Sau đó chạy kiểm tra Elbot.

```bash
npm run handover
```

Chỉ làm giao diện: `npm run dev` mở giao diện trong trình duyệt với backend giả
(`http://localhost:1420`; thêm `?demo=1` để mở sẵn một robot giả lập đã kết nối). Bản debug
của app lấy giao diện từ chính máy chủ dev đó, nên chạy riêng `cargo run -p deltax-pro` sẽ ra
cửa sổ trắng; hãy dùng `npm run tauri dev` để chạy cả hai.

### Phát hành

Tag phiên bản khởi động quy trình build bản nháp cho ba hệ điều hành. Xem
[quy trình phát hành](docs/release.md) và [lịch sử thay đổi](CHANGELOG.md).

### Kiểm thử

Chạy [bộ kiểm tra đầy đủ](docs/engineering/setup.md#full-local-checks) trước khi gửi thay đổi.

`crates/deltax-core/tests/e2e.rs` chạy engine thật với bộ giả lập qua TCP nội bộ: kết nối, về
gốc, di chuyển, chạy chương trình, dừng, lỗi và khôi phục, khởi động lại.

## Điều khiển bằng AI

Bật trong **Settings → AI control** (mặc định tắt). Máy chủ chỉ nghe trên máy này và cần mã truy
cập; AI chỉ được xem cho tới khi bạn bật thêm *Allow AI control*, còn DỪNG thì luôn được phép.
Trang cài đặt có sẵn cấu hình để dán. Với Claude Code (đường dẫn trên macOS; trên Windows và
Linux dùng file chạy của app):

```bash
claude mcp add delta-x -- "/Applications/Delta X Software Pro.app/Contents/MacOS/deltax-pro" mcp
```

`deltax-pro mcp` chuyển tiếp tới phần mềm đang chạy, không bao giờ mở thêm một engine thứ hai.
Khi phần mềm đang tắt hoặc chưa bật máy chủ AI, mọi công cụ trả lời cần bật gì; bật xong không
cần khởi động lại trình AI.

## Tổ chức mã nguồn

Lõi Rust (`crates/`) không biết gì về giao diện, một lớp vỏ Tauri mỏng (`src-tauri/`) và giao
diện React (`src/`). [ARCHITECTURE.md](ARCHITECTURE.md) giải thích các crate, hợp đồng giữa lõi
và giao diện, bộ giám sát an toàn và quy tắc đóng góp;
[docs/product-brief.md](docs/product-brief.md) mô tả phần mềm dành cho ai và những điều phải
làm đúng tuyệt đối.

## Giấy phép

[Apache-2.0](LICENSE).
