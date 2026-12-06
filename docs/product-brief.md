# Delta X Software Pro — Product brief

Trạng thái: **đã duyệt với các mặc định đề xuất** · 2026-12-02
Nguồn: tài liệu, tên màn hình, danh mục lệnh CLI/MCP và tên bộ test của Delta X Software 2.0 (C++/Qt).
Chưa viết dòng code nào. Chưa chạy phần mềm cũ, chưa chạm robot thật.

Delta X Software Pro là bản **viết lại từ đầu** của Delta X Software: phần mềm desktop để kết nối,
điều khiển và lập trình robot Delta X cùng các thiết bị quanh nó (băng tải, encoder, slider, camera).
Công nghệ: Tauri 2 + Rust + React. Chạy trên macOS, Windows, Linux. Mã nguồn mở. Giao diện mặc định
tiếng Anh, có tiếng Việt, sẵn sàng thêm ngôn ngữ khác.

Bản cũ chỉ là nguồn để hiểu **phần mềm làm gì** và các **sự thật cứng** (mục 6). Kiến trúc, class,
dialog và cách đặt tên của bản cũ không được mang sang.

---

## 1. Ai dùng

Suy ra từ tài liệu và các mẫu ứng dụng trên màn hình Start của bản cũ — **cần bạn xác nhận**.

| Người dùng | Họ là ai | Họ cần gì nhất |
|---|---|---|
| **Người tích hợp / kỹ sư lắp đặt** | Dựng một cell: robot + băng tải + camera | Kết nối nhanh, hiệu chuẩn đúng, viết chương trình, chạy thử an toàn từng bước |
| **Người vận hành** | Chạy cell đã dựng xong | Run / Stop rõ ràng, biết cell đang ở trạng thái nào, biết làm gì khi lỗi |
| **Người học, maker, phòng lab** | Dùng robot để bàn (Delta X 1/2) để học và làm demo | Cắm vào là jog được, pick & place đơn giản, vẽ, học G-code |
| **Lập trình viên / người làm AI** | Viết detector Python (YOLO), tích hợp hệ thống khác, dùng AI điều khiển | Giao thức ngoài ổn định (vision, API, MCP), chạy được không cần bấm giao diện |
| **Kỹ thuật viên hỗ trợ Delta X** | Chẩn đoán máy của khách | Đọc được firmware/cấu hình, log giao tiếp, tái hiện lỗi bằng giả lập |

## 2. Dùng để làm gì

1. **Kết nối** robot và thiết bị qua USB serial hoặc TCP, biết ngay thiết bị nào là gì.
2. **Điều khiển tay**: home, jog theo bước / giữ, đi tới toạ độ, bật tắt đầu công tác, đọc/ghi I/O.
3. **Viết và chạy chương trình** G-code / GScript, một hoặc nhiều luồng (mỗi robot một luồng).
4. **Pick & place cố định**: gắp từ vị trí biết trước sang vị trí biết trước.
5. **Nhìn bằng camera**: phát hiện vật (màu, blob, hình tròn, hoặc detector ngoài như YOLO) và đổi
   toạ độ ảnh sang toạ độ robot.
6. **Gắp vật trên băng tải đang chạy**: theo dõi vật bằng encoder, một hoặc nhiều robot chia việc
   trên cùng băng tải mà không gắp trùng.
7. **Vẽ / khắc**: từ nét vẽ tay, SVG/DXF hoặc ảnh thành đường đi của bút hoặc laser.
8. **Bố trí cell 3D**: đặt robot, băng tải, camera vào một hệ toạ độ chung để nhìn tổng thể.
9. **Cho hệ thống khác điều khiển**: dòng lệnh, MCP cho AI, API điều khiển từ điện thoại / ứng dụng khác.

## 3. Quy trình thao tác chính (bản cũ) và chỗ đau

### A. Kết nối và jog lần đầu
Mở project → tab Device → chọn robot → **Auto** quét mọi cổng ở 115200 baud (gửi `IsDelta`, chờ
`YesDelta`) hoặc tự chọn Serial/Socket → Home (`G28`) → jog bằng nút bước.
*Đau:* mọi thứ nằm trong một cửa sổ rất dày; phải tạo project trước khi làm bất cứ việc gì; trạng thái
"đã home" được đoán từ toạ độ Z chứ không phải cờ của firmware; lỗi kết nối khó hiểu.

### B. Viết và chạy một chương trình
Mở tab Program → gõ GScript → Validate (danh sách Problems) → chọn robot mặc định → Run → xem dòng
đang chạy, Watch biến, Console. Nhiều "worker" chạy song song, mỗi worker một chương trình.
*Đau:* bản nháp chưa lưu bị hỏi lại khi đóng; phải nhớ nhiều quy ước (`M98 P...`, `#biến`, `[biểu thức]`);
khi một lệnh bị timeout thì thiết bị bị "cách ly" và phải ngắt/kết nối lại, người dùng khó biết vì sao.

### C. Dựng vision và hiệu chuẩn camera → robot
Thêm camera → chọn nguồn cho Object Detector → chỉnh Perspective / Crop → chọn thuật toán (Find Blobs,
Find Circles, External Script) → **Calibrate XY** (2 điểm) hoặc **4-Point Homography** → kiểm bằng điểm
thứ ba chưa dùng để hiệu chuẩn.
*Đau:* thứ tự bước ẩn trong nhiều tab; đổi resize/crop/perspective là mất hiệu chuẩn mà không có cảnh
báo rõ; có ba cách mapping chồng lên nhau (2 điểm, 4 điểm, Cloud Point với 5 kiểu nội suy).

### D. Gắp trên băng tải đang chạy (một hoặc nhiều robot)
Hiệu chuẩn encoder (mm/count, chiều) → hiệu chuẩn hướng băng tải (điểm A → điểm B) → cấu hình tracking
→ một luồng vision (`captureAndDetect`) + mỗi robot một luồng (`claimObject` → gắp → `completeObject`)
→ chạy thử: chỉ vision → robot chạy khô ở Safe Z → một robot băng tải chậm → thêm robot.
*Đau:* đây là quy trình dài nhất và dễ sai nhất; tham số tracking nhiều và rải rác; không có trình hướng
dẫn từng bước; tài liệu tự ghi nhiều phần "chưa kiểm trên máy thật".

### E. Vẽ
Tab Drawing → vẽ hoặc Import SVG/DXF hoặc trace ảnh → dạy 3 điểm mặt phẳng → đặt Travel Z → Send to
G-code Editor → chạy từ Program.
*Đau:* bản vẽ phải lưu tay (`.dxdraw`), đóng app là mất; không kiểm tra tầm với của robot.

### F. Khi có lỗi
Cell chuyển `FAULTED` → dừng mọi worker → **Recover robot** (kết nối lại, đọc vị trí) → **Reset fault**
(người vận hành xác nhận an toàn) → Home → Run lại.
*Đau:* nhiều nút gần giống nhau (Recover / Reset / Reconnect / Home); thông báo lỗi là thuật ngữ nội bộ.

### G. AI / dòng lệnh
`delta-x-cli run file.gcode`, hoặc cấu hình MCP để AI gọi `get_status`, `run_gscript`…
*Đau:* chỉ chạy khi app desktop đang mở; app đóng thì danh sách tool rỗng; không có chế độ không giao diện.

## 4. Danh mục tính năng

Đề xuất của tôi. Đường cắt v1 là **câu hỏi 1** ở mục 8.

### 4.1 Bắt buộc cho v1 — "kết nối, điều khiển, lập trình"

| # | Tính năng | Ghi chú thiết kế lại |
|---|---|---|
| 1 | **Màn hình đầu**: danh sách thiết bị tự phát hiện với tên dễ hiểu → Connect → jog được trong 2 lần bấm | Không bắt tạo project trước. Có nút "Thử với thiết bị giả lập" khi chưa có robot |
| 2 | **Kết nối** robot qua USB serial và TCP; băng tải, encoder, slider, thiết bị I/O chung | Tự nhận loại thiết bị bằng lệnh bắt tay; nhớ thiết bị theo số serial; lỗi bằng lời thường |
| 3 | **Bảng điều khiển robot**: Home, jog bước/giữ theo XYZ và trục phụ (W/U/V tuỳ model), đi tới toạ độ, tốc độ/gia tốc, đầu công tác (hút, kẹp, bút), ngõ ra/ngõ vào, bật/tắt động cơ, Stop | Stop luôn nhìn thấy. Bảng tự đổi theo model robot |
| 4 | **Điều khiển băng tải / encoder / slider** cơ bản | Chế độ tốc độ, vị trí; đọc/reset encoder |
| 5 | **Console thiết bị**: gửi lệnh thô, xem log TX/RX có thời gian | Nền tảng cho hỗ trợ và chẩn đoán |
| 6 | **Trình soạn GScript**: tô màu, kiểm lỗi trước khi chạy, gợi ý lệnh, Run/Stop, dòng đang chạy, Watch biến | Giữ nguyên ngôn ngữ (câu hỏi 3) |
| 7 | **Runtime GScript**: nhiều worker, chờ ack thật, timeout, trạng thái rõ ràng | Chạy trong lõi Rust, không phụ thuộc giao diện |
| 8 | **Lớp an toàn phía phần mềm**: mỗi thiết bị một lệnh đang chờ, hàng đợi có chủ, trạng thái cell (Ready / Auto / Faulted), chặn jog tay khi đang Auto, khoá chuyển động khi chưa home | Xem mục 6.4 |
| 9 | **Bộ giả lập thiết bị** đúng giao thức (robot X2/X3, X Conveyor, encoder, slider) | Dùng cho test tự động, CI và chế độ demo của người dùng |
| 10 | **Project tự lưu**: chương trình, biến, cấu hình thiết bị, bố cục — không có nút Save bắt buộc | Lưu thành thư mục file văn bản, không dồn vào một file INI chung |
| 11 | **Nhập dữ liệu bản cũ**: `settings.ini`, chương trình `.gcode`/`.gscript` | Báo rõ cái gì nhập được, cái gì không |
| 12 | **MCP cho AI** có sẵn, mặc định chỉ đọc, bật điều khiển là lựa chọn rõ ràng | Giữ tên tool cũ ở chỗ hợp lý (mục 6.8) |
| 13 | **Tiếng Anh + tiếng Việt**, giao diện sáng/tối | Kiến trúc i18n sẵn cho ngôn ngữ thứ ba |
| 14 | **Bộ cài 3 hệ điều hành + tự cập nhật** | Theo quy trình đã dùng ở PortLab |

### 4.2 Để sau (theo thứ tự ưu tiên đề xuất)

| Đợt | Tính năng |
|---|---|
| **v1.1 — Vision** | Camera USB; phát hiện blob / tròn / theo màu; detector ngoài qua HTTP (Delta X Detector API: YOLO…); chỉnh perspective / crop; hiệu chuẩn 2 điểm và 4 điểm; đọc toạ độ robot trên ảnh |
| **v1.2 — Băng tải động** | Tracking theo encoder; hiệu chuẩn băng tải và encoder; claim / release / complete cho nhiều robot; `SYNC` với mô hình thời gian X2; trình hướng dẫn dựng cell từng bước |
| **v1.3** | Drawing (vẽ, SVG/DXF, trace ảnh, bút/laser); Cell 3D |
| Sau đó | Jog bằng chuột (bám theo liên tục); điều khiển từ điện thoại + Control API v1; camera điện thoại; camera công nghiệp Basler/Hikrobot; chế độ Operator (màn hình khoá cho người vận hành); lập trình kéo-thả khối; hệ plugin mới; công cụ dòng lệnh; hiệu chuẩn nội suy nhiều điểm |

### 4.3 Bỏ (cần bạn xác nhận từng dòng)

| Bỏ | Lý do |
|---|---|
| Cửa sổ Account / Authority, các mục Market / Community / Application Case / 3D Printing trên màn hình Start | Có vẻ là phần sót lại, không thấy tài liệu hay test nào nhắc tới |
| Điều khiển từ xa qua TCP kiểu cũ (gọi hàm theo tên nhận từ mạng) | Lỗ hổng bảo mật đã biết; bản cũ cũng đã tắt mặc định |
| Định dạng vision cũ (`#Blobs=`, `ImageJson`, ảnh thô v1) | Không gắn được kết quả với khung hình; Delta X Detector API (HTTP) thay thế |
| SDK plugin C++/Qt (v1/v2/v3) và các plugin DLL cũ | Gắn chặt với Qt và trình biên dịch; không mang sang Rust được. Plugin mới sẽ chạy ngoài tiến trình |
| Server Blockly chạy trên trình duyệt (đã ngừng) | Bản cũ cũng đã tắt |
| Bắt chuột thô chỉ có trên Windows | Thiết kế lại cho cả ba hệ điều hành khi làm jog bằng chuột |
| Bộ điều khiển chuột Python độc lập (`standalone/`) | Ngoài phạm vi ứng dụng |
| Cờ cũ `syncConveyor` / `stopSyncConveyor`, `GetObjectInArea` | Tài liệu cũ ghi là không còn tác dụng thật. Vẫn nhận cú pháp và cảnh báo, để script cũ không vỡ |

## 5. Điểm khó chịu của bản cũ (định hướng thiết kế lại)

1. **Một cửa sổ khổng lồ.** Gần như toàn bộ chức năng nằm trong một màn hình gần 900 control. Người mới
   không biết bắt đầu từ đâu. → Màn hình đầu chỉ có việc cần làm đầu tiên; phần còn lại mở khi cần.
2. **Dữ liệu người dùng không tự lưu.** Bản vẽ, pose 3D chưa Apply, bản nháp chương trình đều có thể
   mất khi đóng. Nhiều thay đổi phải khởi động lại app mới có hiệu lực. → Tự lưu từ ngày đầu.
3. **Cấu hình dồn vào một file `settings.ini` chung** với kiểu dữ liệu riêng của Qt; project thử nghiệm
   lẫn với project thật; khó sao lưu, chia sẻ, quản lý phiên bản. → Mỗi project một thư mục file rõ ràng.
4. **AI và dòng lệnh phải có app đang mở.** → Lõi chạy được độc lập với giao diện.
5. **Cài đặt nặng.** Bản phát hành chỉ có zip cho Windows; macOS/Linux phải tự build với Qt + OpenCV.
   → Bộ cài cho cả ba hệ điều hành, tự cập nhật.
6. **Thông báo lỗi là thuật ngữ nội bộ**, nhiều nút khôi phục gần giống nhau. → Lỗi nói bằng lời thường
   kèm đúng một bước tiếp theo.
7. **Quy trình dài không có người dẫn** (hiệu chuẩn, dựng cell băng tải). → Trình hướng dẫn từng bước,
   có bước kiểm bằng điểm độc lập.
8. **Nhiều đường cũ chồng lên đường mới** (ba kiểu mapping, hai kiểu truy vấn vật, lệnh đồng bộ cũ).
   → Mỗi việc một cách làm.
9. **Khác biệt giữa các model robot chưa được mô tả đủ.** Mới có X3 được rà firmware và X2 được tái lập
   mô hình thời gian; X1 và X S chưa. → Mỗi model một "hồ sơ" khai báo, có giả lập và test riêng.
10. **Tính năng phụ thuộc hệ điều hành** (bắt chuột, nhận diện camera USB chỉ trên Windows). → Ngang
    nhau trên ba hệ điều hành, hoặc không làm.
11. **Camera điện thoại đòi cài chứng chỉ CA lên máy** — quá nhiều bước. → Thiết kế lại khi tới lượt.
12. **Chỉ có tiếng Anh.**

## 6. Sự thật cứng — phải giữ chính xác

Mỗi mục sẽ thành **test nghiệm thu** chạy trên lõi mới (bản ghi giao thức phát lại qua giả lập, vector
vàng, script hợp chuẩn). Cột "Đã có" cho biết nguồn nào đã đủ tin; "Cần ghi" là phần phải bắt bằng PortLab.

### 6.1 Giao thức robot

Chung cho các model (theo tài liệu firmware X3 và ghi chú X2):

- Dòng ASCII kết thúc bằng LF; CR bị bỏ qua. Lệnh và chữ tham số viết HOA, cách nhau bằng dấu cách.
  Không comment, không số dòng, không checksum (trừ kiểu kiểm độ dài cũ `G93 &3`).
- USB serial 115200 8N1. X3 có thêm TCP mặc định `192.168.0.100:8844`.
- Bắt tay: `IsDelta` → `YesDelta`. Nhận dạng: `ROBOTMODEL`, `FirmwareVersion`, `Infor`, `IMEI`.
- Hoàn thành: `Ok` (lệnh chuyển động trả `Ok` khi chạy xong). Lỗi bắt đầu bằng `Unknown:`.
  Một số truy vấn **không** trả `Ok`: `Position`, `G93`, `M57`, `M58`, `M220`…
- `Position` trả `X,Y,Z` (3 đến 6 trục: X,Y,Z,W,U,V).
- Firmware không có ID yêu cầu và không báo tràn hàng đợi (tối đa 50 lệnh; dòng dài quá 80 ký tự bị
  xoá) → host gửi **một lệnh, chờ đúng phản hồi, rồi mới gửi tiếp**; giới hạn dòng 79 ký tự.
- Phản hồi đi theo "cổng nhận lệnh gần nhất" → chỉ dùng một kênh điều khiển tại một thời điểm.
- Lệnh dừng dạng chữ: `Emergency:Stop`, `Emergency:Pause`, `Emergency:Resume`, `Emergency:Reset`.

Khác biệt theo model:

| | Delta X 3 (fw 1.08) | Delta X 2 (nhánh `deltax2`) |
|---|---|---|
| Tham số trên lệnh di chuyển | `F A J S E` đều có hiệu lực; `S`,`E` ≤ `F − 2` | Chỉ `F` (kẹp 900 mm/s). Gia tốc từ `M204 A`, vận tốc đầu/cuối từ `M205 S`. `S` trên `G1` = bật `M03` và trả `Ok` ngay |
| Thời điểm `Ok` | Khi kết thúc chuyển động | Sớm ~50 ms (`AlmostDone`); `M504 E0` dời về cuối |
| Bước tối thiểu | 0,2 mm | 0,2 mm; đoạn thẳng chia theo 20 mm (`M361 P`) |
| Lệnh không trả `Ok` | `G93`, `M57/58`, `M220`… | `G93`, `M7`, `M330`, `G4` không có `P` |
| `G2` / `G3` | Chiều cần kiểm trên máy | `G2` quét chiều góc dương (+X→+Y), ngược thông lệ |
| `M501` / `M502` | **Ngược thông lệ**: `M501` = về mặc định và ghi đè; `M502` = nạp lại từ bộ nhớ | Giống: `M501` = reset xưởng; EEPROM không tự nạp khi khởi động |
| Đã có | Tài liệu rà firmware đầy đủ | Mô hình thời gian khớp firmware; bảng lệnh người dùng |
| Cần ghi | Phiên thật: bắt tay, home, jog, lỗi ngoài vùng, dừng giữa chừng | Như X3 |

**Delta X 1 và Delta X S: chưa có nguồn đáng tin** → cần mã firmware hoặc bản ghi PortLab (câu hỏi 2).

Lệnh nguy hiểm phải ẩn khỏi thao tác thường: `M500/M501/M502`, nhóm xưởng `M400–M406`, `M609/M610`.

### 6.2 Giao thức băng tải, encoder, slider

| Thiết bị | Đã biết | Cần ghi / xác nhận |
|---|---|---|
| **X Conveyor** (fw 1.1.3) | Bắt tay `IsXConveyor` → `YesXConveyor`, 115200. `M310` chọn chế độ (0 ngõ ra, 1 vị trí, 2 tốc độ, 3 chiết áp). `M311` tốc độ có dấu mm/s (`M311 0` = dừng). `M313` tốc độ chạy vị trí, `M312` đích tuyệt đối mm (ack khi tới nơi). `M315 P` dừng lệnh vị trí. Encoder tích hợp: `M316 0` báo tuyệt đối, `M317` đọc → `P0:<giá trị>`, `M317 R` reset | Ý nghĩa `M314 P V`, `M317 T<n>`; phản hồi lỗi; thời gian thật |
| **Băng tải kiểu cũ** (Desktop / Hub / Custom) | `M312` là đích tương đối; encoder trả `M422 C<n>` | Có còn cần hỗ trợ không (câu hỏi 4) |
| **X Encoder / Conveyor Hub** | Kết nối xác nhận bằng `M316 0` → `Ok`. Đọc `M317` → `P<kênh>:<giá trị>` (`P0` tích hợp, `P1..Pn` kênh của Hub). Hub dùng `M422 C<n>`, `M423 C<n>`, `M421 C<n>:<chu kỳ>` | `M318`, `M319`; định dạng báo tự động |
| **Slider** | Kết nối xác nhận bằng `M323` → `Ok`. Bộ lệnh `M320–M323` | Ý nghĩa từng lệnh và phản hồi |

### 6.3 Động học, hình học và mô hình thời gian

- Firmware tự giải động học. Phần mềm cần động học thuận/nghịch cho: hiển thị, kiểm tầm với trước khi
  gửi, và mô hình thời gian.
- Hình học mặc định **X3**: OF 64, F 290, E 105, RF 120, RE 340 mm; hành trình Z 450; giới hạn XY là
  **bán kính** 170 mm; 9600 bước/vòng; Z người dùng = Z nội bộ − 68 mm.
  **X2** (`DELTA_X_PULY_S`): rf 120, re 340,5, f 290, e 106,7 mm; 9600 bước/vòng.
  Giá trị thật nằm trong bộ nhớ robot và có thể khác mặc định → đọc từ robot, không giả định.
- **Mô hình thời gian X2** (dùng cho gắp đồng bộ băng tải): phải khớp firmware từng ngắt — đoạn 20 mm,
  ngắt bước 150 µs, đường tăng tốc SmoothStep, `Ok` sớm, lượng tử hoá timer. Bản cũ đã có bộ đối chiếu
  với mã firmware thật (600.000 lệnh ngẫu nhiên khớp tuyệt đối) → dùng làm vector vàng cho bản mới.

### 6.4 Quy tắc an toàn khi chuyển động (phía phần mềm)

Phần mềm **không phải** chức năng an toàn; E-stop cứng, rào chắn, PLC nằm ngoài. Trong phạm vi của mình:

1. Mỗi thiết bị chỉ có một lệnh đang chờ phản hồi; hàng đợi FIFO có chủ; phản hồi chỉ về đúng chủ.
2. Timeout hoặc mất kết nối giữa lệnh → huỷ hàng đợi, cell chuyển Faulted. Thiết bị đó **bị cách ly**
   cho tới khi có phiên kết nối mới (phản hồi trễ không được gán nhầm cho lệnh mới).
3. **Không bao giờ tự gửi lại** lệnh chuyển động khi kết quả chưa rõ.
4. Lệnh Stop có ưu tiên, có thể huỷ việc đang xếp hàng. Stop không phải E-stop.
5. Jog tay và điều khiển từ xa bị chặn khi cell đang Auto.
6. Reset lỗi cần người vận hành xác nhận rõ ràng; AI/MCP không được tự reset lỗi hay bỏ qua kiểm home.
7. Chặn chuyển động khi chưa home. Sau khởi động, E-stop hoặc home hỏng → coi vị trí là không tin được.
8. Safe-Z do phần mềm bảo đảm (firmware lưu `M207` nhưng không dùng).
9. Giới hạn khi phát luồng G01: tối đa 2 lệnh đã gửi chưa ack; toạ độ làm tròn 0,001 mm; bỏ bước nhỏ
   hơn bước tối thiểu của firmware; kết thúc luồng bằng `M205 S0`; mất ack → dừng luồng.
10. Jog kiểu giữ nút từ xa: mất nhịp giữ quá 450 ms thì ngừng gửi; một lần giữ tối đa 30 giây.
11. Vẽ: Travel Z cao hơn mọi điểm của đường vẽ ít nhất 0,5 mm; laser tắt trước mọi di chuyển không khắc.
12. Mọi server mạng mặc định chỉ nghe trên máy (loopback); mở LAN là lựa chọn rõ ràng.
13. Thông số chuyển động mặc định của firmware X3 là quá mạnh cho lần chạy đầu → áp thông số thận
    trọng trước khi cho chạy thử.

### 6.5 Toán hiệu chuẩn và tracking

- Ba hệ toạ độ: ảnh (pixel) → băng tải (mm, +Y theo chiều băng tải) → từng robot.
- Mapping **2 điểm** (xoay + tỉ lệ đều + tịnh tiến, có lật Y), **4 điểm** (homography phẳng), và nội
  suy nhiều điểm. Đổi resize / perspective / crop / hiệu chỉnh ống kính là mất hiệu lực mapping.
- Băng tải: vị trí vật = vị trí lúc chụp + `đơn_vị(B − A) × quãng encoder có dấu (mm)`; tỉ lệ encoder
  mm/count và chiều; mỗi mẫu encoder đều cập nhật vị trí dùng để claim.
- Vòng đời vật: `TENTATIVE → CONFIRMED → CLAIMED → PICKED`, tạm mất là `LOST`. Mặc định: xác nhận sau
  2 khung, bỏ vật đã xác nhận sau 5 khung mất, đổi loại sau 3 khung, hết hạn khung 3 s, dữ liệu cũ quá
  2 s thì không cho claim, bán kính trùng 5 mm, công bố 50 ms.
- Claim là quyền thuê có thời hạn theo chủ; chọn vật xa nhất về phía cuối băng tải; hai robot tranh một
  vật thì đúng một robot được.

### 6.6 Ngôn ngữ GScript

- 30 từ khoá, 20 lệnh dựng sẵn (`M98 P...` hoặc gọi theo tên), 16 hàm toán, 25 hàm cloudPoint.
- Cú pháp: `#biến`, `[biểu thức]`, tiền tố thiết bị (`robot0 G01 ...`), `SELECT`, `IF/ELIF/ELSE`,
  `FOR/WHILE/SWITCH`, `FUNCTION/LOCAL/RETURN`, `LABEL/JUMP`, kiểu cũ `N/GOTO`, `O.../M98/M99`, `SYNC`.
- Ngữ nghĩa đã chốt trong bản cũ: lỗi số học là lỗi chạy (không âm thầm thành 0), `SWITCH` không rơi
  xuống nhánh dưới, `BREAK/CONTINUE` không vượt qua hàm, tối đa 20 cấp gọi chương trình con, vòng lặp
  thuần tính toán vẫn nhường để Stop có hiệu lực.
- Mã chẩn đoán `GS1xxx` (chặn chạy), `GS2xxx` (cảnh báo), `GSR1xxx` (lỗi chạy); các trạng thái runtime.
- **Bộ hợp chuẩn có sẵn**: 12 file trong `script-example/gscript-command-tour/` cùng các ví dụ
  multi-robot, workshop, vision-moving-pick.

### 6.7 File người dùng đang có

| File | Nội dung | Cách xử lý |
|---|---|---|
| `settings.ini` (thư mục dữ liệu `DeltaRobotSoftware`) | Cài đặt chung + toàn bộ biến theo project (`<project>.<thiết bị>...`) gồm cổng, ma trận hiệu chuẩn, điểm, tham số tracking; kiểu dữ liệu Qt | Trình nhập; không dùng lại làm định dạng mới |
| `.gcode`, `.gscript`, `.nc`, `.dtgc`, `.txt` | Chương trình | Mở trực tiếp, chạy không cần sửa |
| `.dxdraw` | Bản vẽ (JSON có phiên bản, đơn vị mm) | Nhập khi làm Drawing |
| File mapping Cloud Point (JSON), project lập trình khối | Hiệu chuẩn nhiều điểm; chương trình khối | Nhập khi làm tính năng tương ứng |
| `customUI.ini` | Bố cục màn hình Operator | Bỏ, trừ khi giữ chế độ Operator |

### 6.8 Giao tiếp với hệ thống ngoài

- **Detector ngoài**: bản cũ dùng DXV1 (TCP, app là server cổng 8844). Bản Pro bỏ DXV1 (quyết
  định 2026-12-06) và dùng **Delta X Detector API** qua HTTP: đầu dò là server, `GET /info`,
  `POST /detect` với ảnh JPEG, trả `{"objects": [...]}`. Xem `docs/design/external-detector.md`.
- **Tên tool MCP** nên giữ: `get_status`, `list_ports`, `get_devices`, `manage_device`, `connect_robot`,
  `send_device_command`, `get_command_status`, `get_program`, `edit_program`, `save_program`,
  `validate_gscript`, `run_gscript`, `stop_gscript`, `stop_worker`, `list_variables`, `get_variable`,
  `set_numeric_variable`, `get_reference`; nhóm vision / drawing / 3D thêm khi có tính năng.
- **Control API v1** (HTTP JSON: ghép đôi bằng mã dùng một lần, `status`, `jog.step`, `jog.prepare/pulse/stop`,
  `device.command`, `command.status`) và **mã thoát của CLI** — giữ hình dạng khi làm lại các tính năng đó.

## 7. Bộ giả lập và việc ghi giao thức thật

Bộ giả lập mới viết lại bằng Rust từ mục 6.1–6.2, chạy được cả qua TCP lẫn cổng serial ảo. Nó là điều
kiện để agent và CI test mà không có phần cứng. Chỗ nào tài liệu chưa đủ thì cần **bản ghi từ máy thật**,
do bạn thực hiện bằng PortLab đặt giữa phần mềm cũ và thiết bị:

1. Đóng Delta X Software cũ.
2. PortLab → **Start → Monitor → Between a program and a device** → chọn cổng thật của thiết bị, 115200.
3. **Start monitoring**, sao chép đường dẫn cổng ảo (macOS/Linux: `/tmp/portlab-<tên cổng>`;
   Windows: cần cặp cổng com0com).
4. Mở Delta X Software cũ, bỏ chọn **Auto**, kết nối Serial bằng **Enter custom device path…** tới cổng ảo.
5. Làm lần lượt từng kịch bản, mỗi kịch bản một phiên, rồi xuất phiên ra file.

Kịch bản cần ghi cho **mỗi model robot bạn có**: kết nối và nhận dạng · Home · jog từng trục, hai chiều ·
đọc vị trí · một chương trình di chuyển ngắn · bật/tắt đầu công tác · đọc ngõ vào · một lệnh ra ngoài vùng
làm việc · Stop giữa một lệnh di chuyển. Cho **băng tải / encoder / slider**: kết nối · từng chế độ ·
chạy/dừng · đọc và reset encoder · bật báo tự động.

Tôi sẽ gửi danh sách lệnh cụ thể từng kịch bản khi bạn sẵn sàng ghi. Tôi không tự chạy robot.

## 8. Quyết định đã chốt (2026-12-02)

Chủ dự án duyệt toàn bộ mặc định đề xuất:

1. **Đường cắt v1** = mục 4.1 (kết nối, điều khiển, lập trình, giả lập, MCP), phát hành sớm.
   Vision là v1.1, băng tải động là v1.2.
2. **Model robot cho v1**: Delta X 2 và Delta X 3. Hồ sơ model là dữ liệu khai báo, nên các model
   khác (X1, X2 Plus, X3 v2, XS v4/v5) thêm được mà không sửa lõi.
3. **GScript** giữ nguyên ngôn ngữ; script cũ chạy không sửa; nghiệm thu bằng bộ ví dụ có sẵn.
   25 hàm cloudPoint làm cùng đợt hiệu chuẩn nhiều điểm.
4. **Phụ kiện v1**: X Conveyor, X Encoder, Slider X. Băng tải kiểu cũ chỉ làm khi còn khách dùng.
5. **Danh sách "Bỏ" ở mục 4.3** giữ nguyên.
6. **Giấy phép** Apache-2.0. Nơi đặt repo GitHub sẽ hỏi lại trước khi tạo repo hay đẩy code.
7. **Phiên bản** bắt đầu từ 3.0.0; định danh `com.deltaxrobotics.softwarepro`; thư mục dữ liệu riêng,
   chạy song song với bản cũ.
8. **Giữ tên tool MCP** của bản cũ ở chỗ hợp lý; công cụ dòng lệnh mới làm sau v1.
9. **Tài liệu trong repo viết tiếng Anh.** Bản brief này sẽ dịch khi repo công khai.

**Nguồn giao thức thiết bị:** chủ dự án chỉ định <https://docs.deltaxrobot.com> là nguồn chính cho
G-code và cấu hình của robot, băng tải, encoder, slider. Nội dung được trích vào
`docs/reference/devices/`. Khi các tài liệu đó khác với mục 6.1–6.2 ở trên (vốn lấy từ tài liệu của bản
cũ), **`docs/reference/devices/` thắng**; chỗ nào cả hai đều không nói thì mới cần ghi bằng PortLab.

Còn mở, không chặn việc: bạn đang có sẵn model robot nào để chạy thử; có khách dùng nhóm hàm cloudPoint
hay `delta-x-cli` không.

## 9. Những gì chưa được kiểm chứng

- Chân dung người dùng ở mục 1 và danh sách "Bỏ" là suy luận từ tài liệu, chưa có dữ liệu sử dụng thật.
- Chưa đọc: hướng dẫn `.docx`, tài liệu style UI, tài liệu build/phát hành, README của SDK; tài liệu
  plugin, lập trình khối, camera công nghiệp và Cloud Point mới đọc phần đầu.
- Chỉ mở code ở vài chỗ để trả lời câu hỏi cụ thể (chuỗi bắt tay, quy tắc lệnh băng tải/encoder, tên
  tool MCP, tên màn hình, cấu trúc `settings.ini`).
- Ý nghĩa chính xác của `M314`, `M317 T`, `M318–M323` và giao thức của Delta X 1 / X S **chưa biết**.
- Thư mục `~/Developer/deltax-integration-handoff` (backend Orange Pi qua Socket.IO) là một hệ thống
  khác; tôi coi là ngoài phạm vi trừ khi bạn nói khác.

### 9.1 Trạng thái kiểm chứng của bản viết lại (2026-12-02, cuối ngày)

Đã kiểm chứng (trên macOS, **chỉ với bộ giả lập**, chưa chạy máy thật):
- Rust cả workspace: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, 646 test.
- 19 kịch bản đầu-cuối (`crates/deltax-core/tests/e2e.rs`): engine thật nói chuyện với bộ giả lập qua TCP —
  kết nối, về gốc, jog, chạy chương trình, dừng và chốt dừng (X2, X3), mất phản hồi → tạm giữ thiết bị và báo
  lỗi cell, khôi phục, khởi động lại, AI chỉ đọc khi chưa cho phép (kiểm ngay trong engine, cho mọi hàm thay
  đổi thiết bị / chương trình / biến / dự án / cài đặt), AI không tự đổi quyền của mình, chương trình và AI
  không gửi được lệnh ghi bộ nhớ thiết bị hay cài mạng (`operator_only` trong hồ sơ), ví dụ trong app chạy được.
- Giao diện: `tsc`, 355 test, build production; bản giả lập trong trình duyệt dùng đúng danh sách hồ sơ thật
  (`src/api/mock/devices/profiles.json`, có test báo khi lệch).
- Máy chủ MCP: 38 test; chạy thật qua stdio bằng file của bản phát hành (lần trước).
- Vỏ Tauri: 18 test. Bản phát hành macOS (`bundles/`, 3.0.0): cửa sổ mở ngay với vòng chờ, engine khởi động
  sau; lần mở đầu tiên macOS hỏi quyền vào Documents và hộp thoại hiện **trên** cửa sổ (đã chụp màn hình).
  Đó chính là nguyên nhân 16 giây lần trước. Nếu người dùng từ chối, dự án nằm trong thư mục dữ liệu của app.

Chưa kiểm chứng:
- Bấm thử trong cửa sổ bản phát hành; trình AI thật nối vào app đang mở qua HTTP.
- Chọn "Don't Allow" ở hộp thoại Documents trên bản phát hành (chỉ có test đơn vị cho đường dự phòng).
- Windows, Linux; cổng serial thật; mọi thứ trên phần cứng thật.
- Các điểm cần bản ghi từ máy thật (xung đột 1–11), nhất là tư thế Home của Delta X 2 (10) và `DeltaState`
  của Delta X 3 sau khi dừng (11) — xem `docs/reference/devices/README.md`.
- Hành trình của Slider X vẫn là hằng số 300 mm trong giao diện (hợp đồng `ProfileInfo` chưa có trường này).
