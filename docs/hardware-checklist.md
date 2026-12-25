# Checklist chạy thử trên phần cứng thật

Tài liệu này dành cho người chạy thử Delta X Software Pro trên thiết bị thật. Nó liệt kê từng
việc cần thử, điều phần mềm mong đợi, và cái cần ghi lại. Phần mềm mới chỉ được kiểm bằng bộ
giả lập; những gì đã thấy trên máy thật nằm ở bảng ngay dưới đây.

Viết bằng tiếng Việt vì người chạy thử hiện tại dùng tiếng Việt; sẽ dịch khi repo công khai
(như [product-brief.md](product-brief.md)).

## Đã thấy trên máy thật

Bảng này là nơi duy nhất ghi những gì đã thấy trên máy thật. Tài liệu khác chỉ dẫn về đây.

| Ngày | Thiết bị | Đã thấy | Chưa thấy | Nguồn |
|---|---|---|---|---|
| 2026-12-03 | Delta X 2, USB, firmware trước tháng 2/2024 | Kết nối; Home (`G28` → `Ok` sau khoảng 1,8 s, `Position` → `0.00,0.00,-238.00`); một chương trình vẽ hình trên không ở tốc độ thấp. Robot này không trả lời `Infor` và `Emergency:…` | Đầu công tác, vào/ra | `2a8e053` |
| 2026-12-03 | Camera USB "HD USB Camera", macOS; tờ hiệu chuẩn Delta X 4 × 4 | Hình trực tiếp 1280 × 720 trong bước Image. Một ảnh chụp tờ này: đọc 7/8 mã, tìm đủ 9 góc (chạy bằng code) | Bấm hiệu chuẩn trong app với tờ này | bảng cũ của tài liệu này |
| trước 2026-12-06 | Delta X 2 | Jog, Đi tới một vị trí, dạy điểm; một job Vision tìm vòng tròn màu và đưa robot tới phía trên chúng | Gắp vật | CHANGELOG, 1.0.0-beta.1 |
| 2026-12-04 | Camera Hikrobot MV-CS016-10GC (GigE Vision), macOS | Hình trực tiếp trong cửa sổ app; camera giữ quyền khoảng 3 s sau khi một chương trình thoát | USB3 Vision, Windows, Linux | `d313e04`, `6f94572` |
| 2026-12-05 | Camera nhìn một băng tải thật; tờ hiệu chuẩn 8 × 8 | Đo tốc độ băng bằng camera; đọc được tờ hiệu chuẩn chụp nghiêng | Gắp trên băng | `9889ad7`, `db02362` |
| 2026-12-05 | X Conveyor | Trả lời câu hỏi nhận dạng (suy ra từ lỗi cắm nhầm hai dây USB) | Chạy băng từ app | `0e02e74` |
| 2026-12-08 | Delta X 3, firmware V1.02 | Home dừng ở Z −291,28 (bộ giả lập: −303,66); jog xuống ngay sau Home bị app từ chối; giữ jog thì robot giật | Hai chỗ sửa cho lỗi trên chưa được thử lại | `d768b4b` |
| 2026-12-06 và 2026-12-08 | Raspberry Pi 5; Radxa ROCK 5C có màn hình cảm ứng | Cửa sổ app mở được trên cả hai; màn hình của Radxa dùng app trên Mac qua truy cập từ xa | Chạy cell từ hai máy này | `93021a4`, `706055c`, `178c36d` |
| 2026-12-23 | Elbot, từ tay điều khiển | Giữ Z− ở 1 mm/s: máy chủ ghi lúc bắt đầu và lúc nhả | Tay máy đã đáp lại thế nào; mọi việc khác trên Elbot | [roadmap](roadmap.md#status), dòng 4 |

Không lần nào ở trên là buổi thử khép lại một giai đoạn. Mọi mục khác trong tài liệu này
**chưa được thử**.

## Trước mỗi buổi thử

**An toàn**

- [ ] Vùng làm việc trống, không có gì dưới đầu công tác. Tay luôn với tới công tắc nguồn
      hoặc nút dừng khẩn của robot.
- [ ] **Settings → Safety**: bật **Speed limit** (50 mm/s), để nguyên **Require homing before
      moving** và **Cautious motion** ở trạng thái bật.
- [ ] Nhớ rằng nút **STOP** của phần mềm không phải dừng khẩn. Riêng Delta X 2 firmware cũ:
      STOP **không dừng được** chuyển động đang chạy (bảng điều khiển hiện nhãn "STOP limited").
- [ ] Slider X không có lệnh dừng: STOP của phần mềm không dừng được slider đang chạy.
- [ ] Không bật **Allow AI control** trong lúc thử.

**Ghi lại**

1. Mở **+ Add panel → Console**. Bật **Time** và **System**.
2. Trước mỗi mục bấm **Clear**. Làm xong mục đó bấm **Copy all lines shown** và dán vào một
   file văn bản: `fixtures/transcripts/<ngày>-<thiết bị>-<mục>.txt`, ví dụ
   `2026-12-05-delta-x-2-A3.txt`.
3. Dòng đầu file ghi: hệ điều hành, phiên bản app (Settings → About), model và firmware của
   thiết bị, cách nối (USB / Ethernet).
4. Mục nào khác với phần "Mong đợi" thì ghi rõ đã thấy gì. Dừng ở mục đầu tiên có chuyển động
   sai; đừng làm tiếp các mục sau.

Nhật ký của app (khi app treo hoặc thoát): macOS `~/Library/Logs/com.deltaxrobotics.softwarepro/`.

Chỉ cần ghi bằng PortLab đặt giữa **phần mềm cũ** và thiết bị khi phần mềm mới cư xử khác
phần mềm cũ và cần biết phần mềm cũ gửi gì; cách làm ở [product-brief.md](product-brief.md)
mục 7.

**Thứ tự nên làm:** A → B → C → D. Mục E, F, G làm khi có thiết bị tương ứng.

---

## A. Delta X 2 qua USB

| # | Việc làm | Mong đợi | Kết quả |
|---|---|---|---|
| A1 | Cắm robot, mở app, bấm **Connect** trên thẻ của robot | App hỏi chọn model (robot không trả lời `Infor`); chọn Delta X 2. Console: `IsDelta` → `YesDelta`, `DeltaState` → `Free`, `Position` → ba số. Robot không nhúc nhích | |
| A2 | Bấm **Home** | `G28` → `Ok`, `G90` → `Ok`, `Position` → `0.00,0.00,-238.00`. Các nút di chuyển sáng lên | |
| A3 | Jog bước: chọn bước 1 mm, bấm lần lượt Z xuống, X+, X−, Y+, Y− | Mỗi lần bấm robot đi đúng 1 mm, đúng chiều mũi tên; toạ độ trên bảng khớp. Lệnh di chuyển đầu tiên sau Home có kèm các lệnh thông số chậm (`M204`, `M205`, `F` thấp) | |
| A4 | Lặp lại A3 bằng phím ← → ↑ ↓ và Page Up / Page Down (bấm vào bảng điều khiển trước) | Như A3 | |
| A5 | Jog giữ: giữ nút X+ khoảng 2 s rồi thả | Robot đi đều, dừng khi thả. Ghi lại nếu robot còn trôi thêm đáng kể sau khi thả | |
| A6 | **Go to a position**: X0 Y0 Z-300, bấm **Go** | Robot tới đúng điểm | |
| A7 | **Go to a position**: X200 Y0 Z-300 | App từ chối ("That position is outside the reachable area."). Console **không** có dòng `G01` nào | |
| A8 | **Motion settings**: đặt tốc độ 20, đi X50; đặt 50, đi X−50 (giới hạn tốc độ vẫn bật) | Lần hai nhanh hơn thấy rõ. Ghi các dòng app gửi | |
| A9 | **Tool**: bật rồi tắt đầu hút | `M03` → `Ok`, `M05` → `Ok`; bơm chạy rồi tắt. Nếu có kẹp: chọn Gripper (`M360 E1`), bật ở mức 50 | |
| A10 | **Motors**: tắt động cơ | `M84` → `Ok`, tay robot thả lỏng. App báo cần Home lại; bấm **Home** | |
| A11 | Robot đứng yên, bấm **STOP**, rồi thử jog | Jog bị từ chối, app bảo bấm Home. Bấm **Home** thì đi lại bình thường. Sau lần Home này bảng điều khiển hiện "STOP limited" nếu firmware không biết `Emergency:` | |
| A12 | Cho robot đi một đoạn dài và chậm (X−100 → X100, tốc độ 20). Giữa đường bấm **STOP**. **Tay để trên công tắc nguồn** | Ghi lại: robot dừng ngay, hay đi hết đoạn. Với firmware cũ, mong đợi là đi hết đoạn | |
| A13 | Console, gõ `G01 X50 Y0 Z-300 F30`, rồi `G02 X-50 Y0 I-50 J0` | Nửa vòng tròn bán kính 50. Ghi lại đầu công tác đi vòng qua phía **Y dương** hay **Y âm** (mâu thuẫn số 2 giữa các tài liệu) | |
| A14 | Console, gõ `G01 X-50 Y0 Z-300 F25` khi robot đang ở X50 (quãng 100 mm, lý thuyết 4 s) | Ghi thời gian giữa dòng gửi và dòng `Ok` trong Console (mâu thuẫn số 3: `Ok` tới sớm hay khi chạy xong) | |
| A15 | **Taught points**: lưu `P1`, đi chỗ khác, lưu `P2`; bấm → ở `P1`; bấm **Add to program** | Robot về đúng `P1`; chương trình có thêm dòng `G01 X[#P1.X] …` | |
| A16 | Chương trình: chạy ví dụ *Counting loop* (không chuyển động). Rồi mở *Smooth path*: xem các toạ độ ở đầu ví dụ có hợp với robot không, đánh dấu **Đã kiểm trên …** dưới thanh công cụ, chạy với không có gì bên dưới | Dòng đang chạy được tô sáng; chạy hết không lỗi. Khi chưa đánh dấu, bấm Chạy chỉ hiện câu báo chưa kiểm, robot đứng yên. Sửa một số trong ví dụ thì dấu mất. *Smooth path* lần hai mượt hơn lần một | |
| A17 | Đang chạy *Smooth path*, bấm **Stop** của chương trình (`Shift+F5`) | Chương trình dừng; không có Fault. Ghi lại robot dừng ở đâu | |
| A18 | Robot **đứng yên**, không chương trình nào chạy: rút cáp USB | App báo mất kết nối. Cắm lại, **Reconnect**, rồi **Home** | |
| A19 | Thoát app khi đang kết nối, mở lại | Thiết bị và chương trình còn nguyên; robot phải Home lại mới đi | |

Không thử `M500`, `M501`, `M502` (mâu thuẫn số 1): chúng ghi đè cài đặt lưu trong robot.

## B. Camera và gắp vật nằm yên (camera USB + robot)

| # | Việc làm | Mong đợi | Kết quả |
|---|---|---|---|
| B1 | **+ Add panel → Vision**, bước **Image**: chọn camera USB | Hình trực tiếp, không giật. Lần đầu hệ điều hành hỏi quyền dùng camera | |
| B2 | **Draw the area**: kéo một khung quanh mặt bàn | Phần ngoài khung bị loại | |
| B3 | Bước **Parts**: kéo khung quanh một vật, đặt tên, **Add part** | Số vật đếm được đúng với số vật trên bàn. Hai vật chạm nhau hiện viền đứt "Too big"; vật ở mép hiện "Cut off" | |
| B4 | Đổi ánh sáng (che bớt đèn, bật thêm đèn) | Ghi lại số vật đếm được còn đúng không | |
| B5 | Bước **Calibration**, kiểu **Touch points**: cho robot chạm 4 dấu gần 4 góc ảnh, mỗi dấu bấm vào ảnh rồi **Add point**. Thêm dấu thứ 5, tick **Check only** | Sai số từng điểm và điểm kiểm dưới 1 mm. Ghi các con số | |
| B6 | Kiểu **Chessboard + 2 points**: đặt tờ hiệu chuẩn Delta X, nhập cạnh ô đã đo bằng thước, **Find the board** | Số góc tự đổi thành 3 × 3 (tờ 4 × 4) hoặc 7 × 7 (tờ 8 × 8); dòng kết quả có "Delta X sheet, N codes read"; các chấm nằm đúng góc ô | |
| B6b | Cùng kiểu đó với một **bàn cờ thường** in ra (ví dụ 10 × 7 ô), để **Count the corners in the picture** bật, chỉ nhập cạnh ô, **Find the board**. Thử thêm: bàn cờ nằm lệch một góc ảnh, có vật khác trên bàn, một phần bàn cờ ra ngoài ảnh | Dòng kết quả ghi đúng số góc trong (9 × 6); các chấm nằm đúng góc ô. Bàn bị cắt: ra bàn nhỏ hơn, chấm vẫn đúng góc. **Chưa từng thử với ảnh bàn cờ thật**: ghi lại lần nào app nhận nhầm hoặc không thấy | |
| B7 | Tiếp B6: cho robot chạm 2 góc xa nhau của tờ, thêm điểm thứ 3 làm điểm kiểm | **Board scale** gần 1.000. Ghi sai số điểm kiểm | |
| B8 | Bước **Output**: **Take a picture and list the parts**. Jog robot tới đúng tâm 2–3 vật, so toạ độ robot với bảng | Chênh dưới 1 mm. Ghi các cặp số | |
| B9 | Bước **Run**: **Create a pick program**. Sửa các độ cao cho robot của bạn nhưng để Z gắp **cao hơn vật 20 mm**, đầu hút tắt; đánh dấu **Đã kiểm trên …**; chạy | Đầu công tác dừng đúng phía trên từng vật. Robot phải ra khỏi ảnh trước mỗi lần `detect` | |
| B10 | Hạ Z gắp xuống mặt vật, bật đầu hút, chạy lại | Gắp và thả được mọi vật. Ghi số vật gắp trượt | |

### Camera công nghiệp (GigE hoặc USB3 Vision)

Trước tiên có thể thử camera bằng **Viva Studio** (ứng dụng xem camera của thư viện mà app
dùng, tải ở trang releases của viva-genicam): nếu nó thấy camera và hiện hình, app cũng sẽ
làm được. Không cần cài MVS hay pylon. Từ dòng lệnh có thể kiểm tra nhanh bằng
`cargo run -p deltax-vision --example industrial_probe` (tìm camera, chụp 3 ảnh, lưu ảnh
cuối; thêm `-- <id> <file.jpg> <phơi sáng µs> <gain>` để chọn camera và giá trị).

Đã thử trên macOS với Hikrobot MV-CS016-10GC qua cổng mạng của hub USB‑C và bộ cấp
nguồn PoE: thấy camera, có ảnh màu 1440 × 1080, phơi sáng có tác dụng. Lưu ý card
mạng USB 10/100 chip Realtek RTL8152 không được macOS nhận thành cổng mạng; dùng card
1 Gbps (ví dụ AX88179) cho camera GigE.

| # | Việc làm | Mong đợi | Kết quả |
|---|---|---|---|
| B11 | Cắm camera GigE vào card mạng của máy tính (nên là card riêng). Bước **Image**, bấm nút tìm lại camera | Camera hiện trong danh sách với chữ *Công nghiệp*, model và số serial. Ghi model, địa chỉ IP | |
| B12 | Nếu camera ghi *khác mạng*: chọn nó, bấm **Đặt địa chỉ** | Sau vài giây camera có địa chỉ mới cùng mạng với máy tính và hiện hình. Ghi địa chỉ được đặt | |
| B13 | Chọn camera | Hình trực tiếp, không giật, không có vệt thiếu. Ghi định dạng điểm ảnh (Mono8, BayerRG8…) và cỡ ảnh | |
| B14 | Nhập **Phơi sáng** 2000 rồi 10000 µs; nhập **Gain** 0 rồi 6 | Ảnh tối hơn / sáng hơn tương ứng. Mở app của hãng xem giá trị đã được đặt đúng | |
| B15 | Rút dây mạng 5 giây rồi cắm lại, bấm **Thử lại** | Báo lỗi rõ ràng khi rút; cắm lại thì có hình trở lại | |
| B16 | Lặp B5 → B10 với camera này | Như với camera USB | |
| B16b | Tắt app khi đang có hình, mở lại ngay rồi chọn camera | Có hình sau vài giây, không báo *chương trình khác đang dùng camera* (camera giữ quyền điều khiển khoảng 3 giây sau khi app tắt) | |
| B17 | Camera USB3 Vision (nếu có): cắm vào cổng USB 3 rồi làm B11, B13, B14 | Như camera GigE. Trên Windows cần driver WinUSB | |

Nếu dùng lại cell demo vòng tròn hồng: giữ Z khi di chuyển ngang không cao hơn −270, như
chương trình demo ở phần mềm cũ.

## C. X Conveyor và encoder

| # | Việc làm | Mong đợi | Kết quả |
|---|---|---|---|
| C1 | Cắm bo băng tải, **Connect** | Thẻ ghi "X Conveyor" (firmware 2.x) hoặc "Desktop Conveyor" (1.x). Ghi firmware và câu trả lời của `M315` | |
| C2 | **Run the belt**: tốc độ 20, **Forward**. Đánh dấu một điểm trên băng tải, bấm giờ 10 s | Băng tải chạy; quãng đường thật gần 200 mm. Ghi số đo | |
| C3 | **Reverse**, rồi **STOP** | Đổi chiều; STOP dừng băng tải | |
| C4 | **Move to a position**: Target 100, tốc độ 20, **Move** | Băng tải đi 100 mm rồi dừng. Ghi số đo thật | |
| C5 | Encoder: **Read**, **Set to zero**, rồi chạy băng tải đúng 100 mm (đo bằng thước), **Read** lại | Ghi số encoder đọc được. Tỉ lệ = 100 / số đó; dấu âm nếu số giảm. Đây là **scale** dùng ở mục D | |
| C6 | **Automatic reports**: Every 50 ms, **Start** | Console có các dòng `P0:<số>` đều đặn; bảng điều khiển ghi "Reporting every 50 ms". **Stop reports** thì hết | |
| C7 | Nếu có bo X Encoder riêng: lặp lại C5 và C6 trên nó | Như trên | |

## D. Gắp trên băng tải đang chạy (camera + băng tải + robot)

Làm sau khi B và C đều đạt.

| # | Việc làm | Mong đợi | Kết quả |
|---|---|---|---|
| D1 | Vision, bước **Output**: tick **The parts ride on a conveyor**. Cho băng tải chạy tốc độ làm việc với vài vật, robot ngoài ảnh, bấm **Measure with the camera** | Vận tốc đo được khớp với số đo ở C2 (trong khoảng 2 %); dòng kết quả cho biết bám được mấy vật | |
| D2 | **Use this velocity**; chọn encoder ở **Belt position from**, nhập scale từ C5 | Ghi lại các giá trị | |
| D3 | Mở ví dụ *Glue on a moving belt*: sửa `#Example_Belt.X`, `#Example_Belt.Y` theo vận tốc đo ở D1, xem các toạ độ và độ cao có hợp với robot không, đánh dấu **Đã kiểm trên …**. Chạy với keo tắt, không có gì trên băng tải, băng tải 20 mm/s | Bảng điều khiển hiện "Following 20 mm/s"; đầu công tác vẽ hình chữ nhật trong lúc trôi theo băng tải; hết chương trình thì thôi bám | |
| D4 | **Create a pick program** cho việc băng tải. Z gắp cao hơn vật 20 mm, đầu hút tắt, băng tải 20 mm/s | Đầu công tác xuống đúng phía trên từng vật và đi theo nó. Ghi độ lệch nhìn thấy (mm, sớm hay trễ) | |
| D5 | Hạ Z, bật đầu hút | Ghi số vật gắp được / tổng số | |
| D6 | Có encoder: đang chạy, đổi tốc độ băng tải (20 → 30 mm/s), rồi dừng hẳn băng tải vài giây | Robot vẫn xuống đúng vật | |
| D7 | Không encoder: lặp lại D4 với vận tốc nhập tay lệch 5 % | Robot lệch dần theo quãng đường từ camera tới điểm gắp (đây là giới hạn đã biết, ghi lại mức lệch) | |
| D8 | Lệnh tracking, một robot: chạy chương trình "Look" (`captureAndDetect` lặp lại, không chọn thiết bị) rồi chương trình gắp dùng `claimObject` trong hướng dẫn sử dụng, mục *Several robots on one belt*. Z cao hơn vật 20 mm, đầu hút tắt, băng tải 20 mm/s | Bảng Variables hiện `#<list>.Count` đổi theo vật trên băng tải, `#Tracking.0.State` là `READY`; robot xuống đúng từng vật, mỗi vật một lần. Ghi độ lệch | |
| D9 | Đang chạy D8, bấm **Stop** chương trình "Look" | Sau khoảng 2 s `#P0.Status` thành `VISION_STALE` và robot không đi gắp nữa; chạy lại "Look" thì gắp tiếp | |
| D10 | Dạng cũ `G01 … SYNC` (ví dụ trong mục *The older `G01 … SYNC` form*, hoặc chương trình cũ của bạn), một robot, Z cao hơn vật 20 mm, đầu hút tắt, `F` thấp. Trên Delta X 2 phần mềm tự gửi `M204 A1000`, `M205 S20` khi bắt đầu bám | Cuối mỗi lệnh có `SYNC` đầu công tác nằm trên vật. **Ghi độ lệch: bao nhiêu mm, tới sớm hay trễ**, ở hai giá trị `F` khác nhau (đây là số chưa đo trên máy thật: thời gian robot thật đi một đoạn có khớp với cách phần mềm tính hay không) | |
| D11 | Nếu robot có trục xoay: thêm `W` vào một lệnh đang bám (`G01 X… Y… W90` giữa `SYNC (…)` và `SYNC OFF`) | Đầu công tác xoay trong lúc vẫn bám theo vật | |
| D12 | Khi có hai robot trên cùng băng tải: hiệu chuẩn camera với từng robot (bước **Calibration**, chọn robot ở **Robot**). Mỗi robot một chương trình gắp (`"robot0"`, `"robot1"`, biến riêng `#P0`, `#P1`), vùng hỏi theo toạ độ của chính robot đó | Không vật nào bị hai robot cùng đi gắp; ghi độ lệch của từng robot | |
| D13 | Camera đặt trước robot, robot không với tới vùng camera nhìn: bước **Calibration**, tick **The marks ride the belt**. Dừng băng, đặt 4 dấu trên băng (cao bằng mặt vật), bấm từng dấu trên ảnh → **Add mark**; chạy băng tới robot, dừng, chạm từng dấu → **Touch**; chạy thêm ≥ 50 mm, chạm lại một dấu → **The tool is on it again** | Dòng kết quả ghi hướng băng (độ) và tỉ lệ gần 1.000. Ghi sai số các điểm, hướng và tỉ lệ. Đo bằng thước góc giữa băng và trục X robot để so | |
| D14 | Băng tải không có encoder, phần mềm điều khiển: chọn X Conveyor ở **Belt position from**. Trong chương trình: `conveyor0 M310 2`, `conveyor0 M315 A500`, rồi chạy / dừng băng bằng `conveyor0 M311 …`. Z cao hơn vật 20 mm, đầu hút tắt | Robot xuống đúng phía trên vật cả khi băng vừa chạy lại sau lúc dừng. Ghi độ lệch, nhất là với vật đi qua lúc băng tăng tốc | |
| D15 | Băng chỉ có công tắc, không encoder, camera đặt trước robot: hiệu chuẩn bằng **Tool along the belt** (bàn cờ 4 × 4 ô 20 mm → tìm bàn cờ; dụng cụ 4 dấu cách 50 / 100 / 50 mm, đặt 3 lần ngang bề rộng băng + 1 lần **Check only**). Ở bước 4 nhập **Belt speed** đúng tốc độ băng | Mỗi lần đặt: P3–P4 khi chạm và P1–P2 trên ảnh gần 50 mm, lệch góc < 0.5°. Ghi sai số kiểm tra, hướng băng (độ). Đo bằng thước góc giữa băng và trục X robot để so | |
| D16 | Sau D15: chạy băng, chương trình "Look" + chương trình gắp (Z cao hơn vật 20 mm, đầu hút tắt), **Picture delay** = 0 | Ghi robot tới sau hay trước vật bao nhiêu mm (d). Nhập **Picture delay** = d ÷ tốc độ × 1000 ms, chạy lại: robot phải nằm trên tâm vật. Ghi giá trị độ trễ của camera | |

## E. Delta X 3 (khi có máy)

| # | Việc làm | Mong đợi | Kết quả |
|---|---|---|---|
| E1 | Kết nối USB | `Infor` trả nhiều dòng có `Model:` và firmware; app tự nhận Delta X 3. Ghi nguyên văn | |
| E2 | Kết nối Ethernet: gõ địa chỉ IP, cổng 8844 | Như E1. Ghi IP mặc định của robot (mâu thuẫn số 6) | |
| E3 | **Home** | `Emergency:Resume`, `G28`, `G90`, các lệnh thông số, `Position`, mỗi dòng có trả lời. Ghi toạ độ sau Home | |
| E4 | Lặp lại A3–A10 và A13–A19 | Như Delta X 2. Thêm: trục W, U; **Motors** bật lại được (`M85`) | |
| E5 | **Inputs and outputs**: bật tắt từng ngõ ra, đọc ngõ vào | `M03 D<n>` / `M05 D<n>` → `Ok`; `M07` trả một dòng cho mỗi ngõ vào | |
| E6 | Robot đứng yên: Console gõ `Emergency:Stop`, rồi `DeltaState` | Ghi câu trả lời của `DeltaState` (mâu thuẫn số 11) | |
| E7 | Nhấn nút dừng khẩn trên robot, rồi thử **Connect** | Ghi lại: kết nối được hay hết thời gian chờ | |
| E8 | A12 trên Delta X 3 (STOP giữa một chuyển động chậm) | Ghi lại robot dừng ngay hay đi hết đoạn | |
| E9 | Console gõ một lệnh không có thật, ví dụ `G999` | Ghi câu trả lời (`Error:…` hay `Unknown:…`, mâu thuẫn số 5) | |

## F. Slider X (khi có máy)

**Slider không có lệnh dừng.** Để hành trình trống và tay gần nguồn.

| # | Việc làm | Mong đợi | Kết quả |
|---|---|---|---|
| F1 | Cắm slider, **Choose device type…** → Slider X, **Connect** | Kết nối không gửi lệnh nào. Slider không nhúc nhích | |
| F2 | **Home** | `M320`. Ghi lại slider có trả `Ok` không và sau bao lâu (mâu thuẫn số 7). Nếu không có trả lời nào: có thể tốc độ cổng không phải 115200 | |
| F3 | Tốc độ 20, **Target position** 100, **Move** | Slider tới 100 mm. Ghi số đo thật | |
| F4 | **Release** | Đẩy tay được; app đòi Home lại | |

## G. Windows và Linux

Cần một bản build cho hệ đó: build từ mã nguồn trên máy đó (`npm ci`, rồi
`npm run tauri build`), hoặc lấy từ GitHub Actions sau khi code được đẩy lên.

| # | Việc làm | Mong đợi | Kết quả |
|---|---|---|---|
| G1 | Cài và mở app | Cửa sổ mở, màn hình đầu hiện | |
| G2 | Cắm robot | Thẻ thiết bị hiện với tên cổng (Windows: `COM…`). Windows có thể cần driver USB-serial của bo mạch; Linux thường cần quyền mở cổng serial (nhóm `dialout`) | |
| G3 | A1, A2, A3 | Như trên macOS | |
| G4 | B1 (camera USB) | Hình trực tiếp. **Camera chưa từng được thử trên Windows và Linux** | |
| G5 | **Try the simulator** → Start, mở ví dụ *Pick and place*, chạy | Chạy hết không lỗi | |

## H. Bản phát hành trên macOS

| # | Việc làm | Mong đợi | Kết quả |
|---|---|---|---|
| H1 | Mở bản build mới lần đầu; ở hộp thoại hỏi quyền vào Documents chọn **Don't Allow** | App vẫn mở; dự án nằm trong thư mục dữ liệu của app | |
| H2 | **Settings → AI control**: bật máy chủ, nối một trình AI theo dòng lệnh hiện trên trang, để **Allow AI control** tắt | AI xem được thiết bị và chương trình; mọi lệnh điều khiển bị từ chối; từng lần gọi hiện trong app | |
| H3 | **Settings → About → Updates** | Bản build tự làm báo rõ là không kiểm tra cập nhật. Cập nhật thật chỉ thử được sau khi có khoá cập nhật và một bản phát hành công khai | |

## I. Bản đồ cell trong Workspace (camera, băng tải, khay)

Làm cùng lúc với B và D: mở panel **Workspace**, bật **Cell**. Bản đồ chỉ vẽ, không gửi gì
tới thiết bị.

| # | Việc làm | Mong đợi | Kết quả |
|---|---|---|---|
| I1 | Sau khi hiệu chuẩn camera (B): nhìn khung nét đứt trên hình nhìn từ trên | Khung nằm đúng chỗ camera nhìn so với robot (đo bằng thước hai góc khung). Camera nằm ngoài tầm với: hình thu nhỏ lại để chứa cả khung | |
| I2 | Chạy chương trình gắp vật nằm yên (B), Z cao hơn vật 20 mm | Các vật hiện đúng số lượng, đúng hướng, đúng màu loại; đầu robot (chấm) đi vào đúng vòng tròn mục tiêu. Ghi độ lệch giữa chỗ vẽ và vật thật | |
| I3 | Băng tải không encoder (D4): chạy chương trình gắp trên băng | Dải băng và mũi tên đúng chiều chạy thật; vùng gắp nằm đúng đoạn băng trong chương trình; vật trôi trên hình cùng nhịp với vật thật; chấm robot nằm trong vòng tròn lúc gắp | |
| I4 | Băng tải có encoder (D6): đổi tốc độ băng, rồi dừng băng vài giây | Vật trên hình chậm lại, dừng và chạy lại cùng lúc với băng thật (**chưa từng thử: vị trí lấy từ số đếm encoder**) | |
| I5 | Cố ý làm lệch: nhập vận tốc băng sai 10 % (không encoder), hoặc xê dịch camera 10 mm sau khi hiệu chuẩn | Lệch vận tốc: vòng tròn trượt dần khỏi vật thật dọc băng. Lệch camera: vật bị vẽ lệch ngay từ ảnh. Ghi lại nhìn hình có phân biệt được hai lỗi này không | |
| I6 | Làm một khay bằng **Tray / pallet**, chạy chương trình đi qua các ô | Khay hiện viền và tên đúng chỗ; chấm robot đi qua đúng các ô | |

## J. Robot 3D trong Workspace

Mở panel **Workspace**, bấm **3D**. Khung 3D chỉ vẽ, không gửi gì tới robot.

| # | Việc làm | Mong đợi | Kết quả |
|---|---|---|---|
| J1 | Delta X 2, Delta X 3 và Delta X S (cỡ đang có) sau Home: đứng trước robot, so với hình (nút **Nhìn từ trước**) | Tay 1 (hướng −Y) trên hình là đúng tay 1 của robot thật; hộp điện, nút bấm, đầu nối nằm đúng phía. **Chưa thử: hướng thân robot so với tay 1 chỉ suy ra từ file CAD** | |
| J2 | Jog X+, Y+, Z− từng 50 mm | Bàn di động trên hình đi đúng chiều với robot thật; tay và thanh nghiêng giống thật | |
| J3 | Chạy một chương trình gắp đặt nhanh | Hình đi theo robot, không giật, không chậm hơn robot quá nửa giây | |
| J4 | Delta X 3 có đầu hút: so chiều dài đoạn công cụ trên hình với đầu hút thật | Chấm đầu công cụ trên hình nằm ở chỗ đầu hút thật (Z offset 68 mm của profile) | |
| J5 | Delta X S: Home, rồi `G01 Z` xuống giữa vùng làm việc; so độ cao bàn di động trên hình với máy thật | Hình và máy thật cùng độ cao: profile lấy Z từ đỉnh robot (khớp vai thấp hơn 193,5 mm). Trục 4 (ống lồng) trên hình co duỗi theo bàn di động | |
| J6 | Delta X S: trong bảng Điều khiển chọn **Số trục** đúng với robot (3 đến 6) | Chỉ hiện các trục robot có (vị trí, nút jog, Đi tới một vị trí, hình 3D); robot không nhận lệnh nào khi đổi. Trên D800, vỏ hộp số trên hình giống vỏ thật: **vỏ hộp số và vỏ hộp điện lấy từ file CAD D800 cũ hơn (v1, 2026-05-15) vì file v5 không có, chưa so với máy thật**. Với 5–6 trục, cụm cổ tay (trục 5, 6) trên hình D800 giống cổ tay thật (một cụm, hai động cơ); D400 và D600 chưa có hình cổ tay | |

## K. Plugin có thêm quyền (Delta X Learn, công tắc điều khiển)

| # | Làm gì | Mong đợi | Kết quả |
|---|---|---|---|
| K1 | Bật **Chế độ nhà phát triển**, cài Delta X Learn từ file, xem hộp thoại cài | Liệt kê các quyền (camera, file, chương trình phụ là bộ tìm) và cảnh báo chương trình phụ chạy với toàn quyền của máy | |
| K2 | Mở Learn; nếu máy chưa có Ultralytics, đọc hướng dẫn rồi bấm **Cài đặt** (tải 1–2 GB) | Chỉ tải sau khi bấm; xong thì dòng trạng thái ghi "Sẵn sàng" và GPU của máy | |
| K3 | Thẻ **Thu ảnh**, job có camera thật: chụp liên tục 30–50 ảnh khi băng tải chạy | Ảnh đúng vùng tìm của job; ảnh giống ảnh trước bị bỏ; Vision gợi ý khung (nét đứt) | |
| K4 | Thẻ **Gán nhãn**: nhận gợi ý (A), sửa khung bằng chuột và bằng màn hình cảm ứng; thử **Khung xoay** và Q/E | Khung đúng chỗ kéo; khung xoay nằm dọc theo vật; Esc vẫn là DỪNG | |
| K5 | Thẻ **Huấn luyện**, bấm **Huấn luyện** (60 vòng) | Có tiến độ, mAP và thời gian còn lại; xong thì lưu thành v1 | |
| K6 | Thẻ **Kiểm tra**: kiểm tra v1, kéo thanh độ chắc chắn, bấm **So với Vision** | Số bỏ sót / nhận sai hợp lý; ảnh lỗi hiện đúng chỗ sai; khung mô hình nằm trên vật thật | |
| K7 | Thẻ **Sử dụng**: **Dùng** v1, **Dùng mô hình tìm chi tiết cho job này**, rồi gắp vật với robot | Job có một chi tiết cho mỗi lớp; robot gắp đúng vật; vật ngoài tầm với bị bỏ; với khung xoay, góc gắp theo vật | |
| K8 | Chạy sản xuất một lúc, rồi mở **Ảnh Vision chưa chắc chắn** ở thẻ Thu ảnh | Có ảnh để duyệt; thêm vào, gán nhãn, huấn luyện v2; quay lại v1 được | |
| K8b | Máy này: thẻ **Huấn luyện**, **Xuất gói huấn luyện…** ra USB. Máy có card đồ hoạ: cài Delta X Software Pro và Learn, mở một project trống, **Mở gói huấn luyện…**, huấn luyện, **Lưu mô hình…**. Về máy này: thẻ **Sử dụng**, **Đưa mô hình vào** file `.dxmodel` | Gói mở đủ ảnh và nhãn ở máy kia; mô hình về thành phiên bản mới, giữ mAP và ngưỡng, ghi "đưa vào từ …"; sửa một nhãn trước khi đưa về thì có cảnh báo | |
| K9 | Plugin có `devices.control` (khi có): bật **Cho phép plugin này điều khiển**, cho nó Home và jog | Thanh trên cùng ghi tên plugin; panel Sản xuất ghi từng lệnh; Esc dừng ngay; tắt công tắc thì lệnh tiếp theo bị từ chối | |

## M. Vị trí và góc sau Home

Chỉ hỏi, không chuyển động thêm. Bộ giả lập lấy câu trả lời từ tài liệu, nên ghi nguyên văn dòng nhận được.

| # | Làm gì | Mong đợi | Kết quả |
|---|---|---|---|
| M1 | Mỗi robot, ngay sau Home: gửi `Position` trong **Console** | Vị trí Home. Delta X 3: khoảng Z −291 trên V1.02. Ghi firmware kèm theo | |
| M2 | Elbot, ngay sau Home: gửi `Position` rồi `Angle` | Sáu góc khớp đều gần 0, và vị trí khớp với góc | |
| M3 | Elbot: xoay một khớp 5° bằng bảng Điều khiển, rồi gửi `Angle` | Khớp đó đổi đúng 5°, khớp khác giữ nguyên | |

## L. Dừng khẩn cấp đấu vào module I/O

Chưa thử mục nào trên máy thật. Mạch dừng khẩn cấp cắt nguồn phải có trước; app chỉ đọc một tiếp điểm phụ.

| # | Làm gì | Mong đợi | Kết quả |
|---|---|---|---|
| L1 | Máy đứng yên, nhấn nút dừng khẩn cấp, rồi thử Home và jog | App báo lỗi và khoá; Home và jog bị từ chối, đọc vị trí vẫn được | |
| L2 | Nhấn nút **trước** khi mở dự án | Vừa đọc được tín hiệu là app khoá và báo lỗi; không lệnh nào chuyển động | |
| L3 | Giữ nút jog, rút dây mạng của module I/O | Robot dừng và app báo lỗi. Ghi thời gian từ lúc rút đến lúc dừng | |
| L4 | Nhả nút, cắm lại module, xoá lỗi, Home | Xoá lỗi chỉ được sau khi nhả nút và đọc lại được tín hiệu | |

## Sau buổi thử

Gửi lại các file trong `fixtures/transcripts/` cùng ghi chú những mục sai. Từ đó sẽ:

- sửa hồ sơ thiết bị (`profiles/`) và bộ giả lập cho khớp máy thật;
- đóng các mâu thuẫn còn mở trong [reference/devices/README.md](reference/devices/README.md);
- thêm một dòng vào bảng [Đã thấy trên máy thật](#đã-thấy-trên-máy-thật), và chỉ ở đó.
