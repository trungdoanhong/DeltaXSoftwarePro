# Đóng túi vào thùng · D800, hai băng tải, PLC

Robot Delta X S D800 có trục W gắp túi mỏng hình chữ nhật trên băng 1 đang chạy, xoay túi cho thẳng rồi xếp vào thùng carton đứng yên trên băng 2. PLC chạy và dừng băng 2.

![Nhìn từ trên xuống: camera, vùng gắp trên băng 1, robot và thùng trên băng 2](cell.svg)

Ai làm việc gì:

- Camera tìm túi, đo vị trí và hướng cạnh dài.
- Ứng dụng điều khiển robot. Khi thùng đầy, nó gửi cho PLC một xung để đổi thùng.
- PLC chạy băng 2, dừng khi thùng mới tới cảm biến và báo lại cho ứng dụng.
- Băng 1 chạy liên tục, không cần nối với ứng dụng.

Cell này hợp khi túi không cần xếp theo logo, mỗi lớp có tối đa 2 × 3 túi và thùng đứng yên lúc xếp.

Cần chuẩn bị:

- Robot D800 có trục W, đầu hút chân không nối ngõ ra D0.
- Camera cố định nhìn xuống băng 1, trước vùng gắp.
- PLC có Modbus TCP hoặc Modbus RTU.
- Một cảm biến thấy thùng ở đúng chỗ xếp và một tín hiệu cho biết băng 2 đã đứng yên.
- Mạch dừng khẩn cấp ngắt được robot và cả hai băng tải.

> Nút DỪNG và phím Esc trong ứng dụng dừng robot, nhưng không dừng băng tải do PLC chạy. Phần mềm này không thay cho mạch dừng khẩn cấp.

> Chu trình này mới được kiểm trên giả lập. Trên máy thật, hãy làm đủ các bước chạy chậm trong hướng dẫn.

## Tập trên giả lập

Làm bước này trước khi có máy. Không có gì thật chuyển động.

1. Ở màn hình đầu, bấm **Dự án mới**, đặt tên, chọn **Đóng gói vào thùng** rồi bấm **Tiếp**.
2. Chọn robot Delta X S, rồi chọn cỡ 800 mm ở ô bên cạnh.
3. Để bật **Thử trên giả lập trước**.
4. **Xoay vật bằng trục W**: chọn **Xoay thẳng theo cạnh · Không cần logo**.
5. **Chế độ băng tải thùng**: chọn **Theo nhịp · Dừng để xếp đầy thùng**.
6. Chọn số hàng và số cột. Nhập **Chiều sâu trong** và **Số lớp**, thêm **Độ cao một lớp** nếu có nhiều lớp. Trên giả lập, thùng của D800 sâu được tối đa 66 mm.
7. Bấm **Tạo cell**, rồi **Mở màn hình vận hành**.
8. Bấm **Về gốc**, xác nhận, rồi bấm **Chạy**.

Xem robot xếp đầy một thùng, băng 2 đưa thùng mới tới, rồi robot xếp tiếp. Trên giả lập, một X Conveyor giả lập làm việc của PLC. Dự án cho máy thật sẽ dùng tín hiệu PLC.

Muốn tập đo tốc độ băng, hãy đổi **Tốc độ băng** trong Vision, bước **Ảnh**, rồi đo lại ở bước **Đầu ra**.

## Chuẩn bị tín hiệu PLC

Ứng dụng là Modbus client, PLC là Modbus server (slave). Bật Modbus server trên PLC; một số dòng PLC cần thêm một khối chương trình cho việc này. Cell dùng ba tín hiệu:

| Tên | Bên ghi | Ý nghĩa |
|---|---|---|
| `Box` | PLC | 1 khi có thùng ở đúng chỗ xếp |
| `Stopped` | PLC | 1 chỉ khi băng 2 đã đứng yên hẳn |
| `Advance` | Ứng dụng | Xung 100 ms: đổi một thùng |

Địa chỉ gợi ý. Ứng dụng đếm địa chỉ từ 0; cột cuối là cách nhiều tài liệu PLC ghi:

| Tên | Loại | Địa chỉ | Tài liệu PLC |
|---|---|---|---|
| `Box` | **Bit ngõ vào** | 0 | 10001 |
| `Stopped` | **Bit ngõ vào** | 1 | 10002 |
| `Advance` | **Bit ngõ ra (coil)** | 0 | 00001 |

Nếu PLC chỉ có thanh ghi, dùng ba **Holding register** với giá trị 0 hoặc 1. `Advance` phải đọc và ghi được, vì ứng dụng đọc lại nó trước mỗi lần đổi thùng.

- `Stopped` nên lấy từ biến tần hoặc encoder của băng 2. Nếu không có, PLC đợi một khoảng sau khi ngắt lệnh chạy rồi mới báo 1.
- Lọc rung cho `Box`. Nắp thùng hoặc khe hở không được làm tín hiệu chớp.
- Ứng dụng đọc tín hiệu theo chu kỳ, mặc định 100 ms. Mỗi trạng thái cần kéo dài ít nhất 200 ms, nên khe giữa hai thùng phải đủ dài.

> Không nối `Advance` thẳng vào contactor. Dùng nó làm yêu cầu cho chương trình PLC, để PLC giữ liên động và an toàn của băng.

## Viết trình tự trong PLC

![Giản đồ ba tín hiệu Advance, Stopped và Box qua một lần đổi thùng](plc.svg)

Một lần đổi thùng, theo số trên hình:

1. Robot đã nâng khỏi thùng đầy. Ứng dụng bật `Advance` trong 100 ms.
2. PLC chạy băng 2 và đưa `Stopped` về 0 ngay.
3. Thùng đầy rời cảm biến, `Box` về 0.
4. Thùng mới tới cảm biến, `Box` lên 1. PLC dừng băng.
5. Băng đứng yên hẳn, PLC đưa `Stopped` lên 1. Robot bắt đầu xếp.

Ba điều bắt buộc:

- Chỉ đổi thùng ở cạnh lên của `Advance`. Giữ `Advance` ở 1 không được làm băng chạy thêm.
- `Stopped` phải về 0 trước khi thùng mới tới cảm biến. Nếu không, chương trình dừng và báo lỗi.
- Trong lúc robot xếp, `Box` và `Stopped` phải giữ ở 1.

Ví dụ bằng Structured Text. Đổi tên biến và thêm liên động của máy bạn:

```
AdvanceEdge(CLK := Advance);

IF NOT SafetyOk THEN
  Step := 0;
ELSE
  CASE Step OF
    0: (* chờ yêu cầu *)
      IF AdvanceEdge.Q THEN
        Step := 1;
      END_IF
    1: (* thùng cũ đi ra *)
      IF NOT Sensor THEN
        Step := 2;
      END_IF
    2: (* chờ thùng mới *)
      IF Sensor THEN
        Step := 0;
      END_IF
  END_CASE
END_IF

RunBelt2 := SafetyOk
  AND (Step <> 0);
Standstill(IN := NOT RunBelt2,
  PT := T#300ms);
Stopped := Standstill.Q;
Box := Sensor;
```

Nên thêm thời gian chờ trong PLC: nếu quá lâu không có thùng, dừng băng và báo người vận hành. Thời gian 300 ms ở trên chỉ là ví dụ. Hãy đo thời gian băng dừng hẳn trên máy của bạn.

## Tạo dự án cho máy thật

1. Bấm **Dự án mới**, đặt tên, chọn **Đóng gói vào thùng**, rồi bấm **Tiếp**.
2. Chọn Delta X S và cỡ 800 mm. Tắt **Thử trên giả lập trước**.
3. **Xoay vật bằng trục W**: chọn **Xoay thẳng theo cạnh · Không cần logo**.
4. **Hướng cạnh dài trong thùng**: 0 là dọc theo trục X của robot, 90 là vuông góc với X.
5. **Chế độ băng tải thùng**: chọn **Theo nhịp · Dừng để xếp đầy thùng**. **Bộ điều khiển băng 2**: chọn **PLC · Một nhịp mỗi xung**.
6. Giữ `io0`, `Box`, `Stopped` và `Advance`. Nếu đổi tên ở đây, hãy dùng đúng tên đó khi thiết lập tín hiệu.
7. Chọn **Hàng** và **Cột** của một lớp. **Chờ mỗi bước (s)** phải dài hơn thời gian đổi một thùng.
8. Nhập kích thước thùng, rồi bấm **Tạo cell**.

Cách đo thùng:

- **Chiều sâu trong**: từ đáy tới mép cao nhất, tính cả nắp nếu nắp dựng đứng. Túi mềm thường võng xuống dưới đầu hút, nên cộng thêm phần võng đo được.
- **Độ cao một lớp**: xếp thử vài lớp bằng tay, đo tổng độ cao rồi chia cho số lớp.

Robot đi ngang ở độ cao hơn miệng thùng 30 mm. Độ cao này không được vượt quá Z −728 của D800, nên băng 2 phải đặt đủ thấp so với robot. Chương trình tự kiểm điều này khi bắt đầu.

## Kết nối robot và kiểm trục W

> Dọn trống vùng robot với tới và đứng ngoài vùng đó. Đặt tay gần nút dừng khẩn cấp.

1. Mở dự án, bấm **Thêm thiết bị** và kết nối Delta X S. Kiểm tra đúng cỡ D800.
2. Trong **Điều khiển**, đặt **Số trục** là 4, rồi bấm **Về gốc**.
3. Jog từng trục với bước nhỏ. Xem số X, Y, Z và W có đổi đúng chiều không.
4. Jog W tới −90 rồi +90. Dây hơi và dây điện không được căng hay xoắn.
5. Nhìn W khi tăng góc: đầu gắp phải quay từ chiều X+ sang chiều Y+. Nếu quay ngược, hãy sửa chiều trục W trên robot trước khi đi tiếp.
6. Ở **Đầu công tác**, chọn **Giác hút**, bấm **Bật** rồi **Tắt**. Thử giữ một túi thật.

Nếu W không có số, trục W chưa được bật trên robot. Chọn robot trong **Console** và gửi `M60 D1`. Robot lưu lại thiết lập này. Nếu W không tới được ±90, giới hạn trục W đang quá hẹp; hãy đổi giới hạn theo tài liệu của robot, sau khi chắc dây không bị xoắn.

## Kết nối PLC và thử tín hiệu

1. Bấm **Thêm thiết bị**, mở thẻ **PLC / I/O**, chọn **Mạng (Modbus TCP)**.
2. Nhập địa chỉ IP của PLC. Cổng thường là 502, **Unit** thường là 1. Bấm **Kết nối**. PLC dùng RS-485 thì chọn **Đường serial (Modbus RTU)**.
3. Trong **Điều khiển**, chọn thiết bị PLC và bấm **Thiết lập tín hiệu**.
4. Thêm `Box`, `Stopped` và `Advance` với loại và địa chỉ như trong PLC.
5. Đặt **Đọc mỗi** là 50 ms nếu PLC và mạng đáp ứng được, rồi bấm **Lưu**.

Dự án cần đúng một thiết bị tên `io0`. Thiết bị PLC đầu tiên của dự án có tên này.

Thử từng dòng, khi vùng băng 2 trống người:

| Làm gì | Phải thấy |
|---|---|
| Trạm trống, băng 2 đứng | `Box` tắt, `Stopped` bật |
| Đưa một thùng vào cảm biến | `Box` bật và không chớp |
| Bật `Advance` rồi tắt | Băng đi đúng một thùng, `Stopped` tắt rồi bật lại |
| Bật `Advance` và giữ | Băng vẫn chỉ đi một thùng. Tắt `Advance` khi thử xong |

Chưa đúng dòng nào thì sửa PLC trước khi đi tiếp.

## Cài camera và hiệu chuẩn

Mở **Vision**, chọn tác vụ `Belt` mà dự án đã tạo.

1. Bước **Ảnh**: chọn camera. Dùng **Vẽ vùng** để chỉ lấy mặt băng, bỏ thành băng và chân robot.
2. Túi bóng: dùng đèn tán xạ và bật **Bỏ qua chói (vật bóng)**.
3. Băng đang chạy: đặt phơi sáng ngắn, khoảng 1–2 ms, để mép túi không nhoè. Tăng đèn nếu ảnh tối.
4. Bước **Hiệu chuẩn**: robot phải đã về gốc. Các dấu phải nằm ở độ cao mặt trên của túi.

Chọn **Cách hiệu chuẩn** theo chỗ đặt camera:

- Robot chạm được mọi chỗ camera thấy: dùng **Chạm điểm** với ít nhất 4 dấu trải rộng, hoặc **Bàn cờ + 2 điểm**. Thêm một điểm **Chỉ để kiểm tra** để biết sai số thật.
- Robot không với tới vùng camera: đánh dấu **Dấu nằm trên băng tải (robot không với tới vùng camera nhìn)**. Cách này cần encoder của băng, hoặc băng do ứng dụng chạy.
- Robot không với tới và băng 1 không có encoder: chọn **Bàn cờ + 2 điểm**, rồi **Dụng cụ dọc băng tải**.

Đọc sai số ở **Kết quả**. Nếu kết quả là **Lệch quá nhiều**, xoá điểm có sai số lớn và lấy lại.

> Không dời camera sau khi hiệu chuẩn. Nếu camera bị chạm, hãy hiệu chuẩn lại.

Vùng camera nhìn dọc băng nên dài hơn một túi cộng với quãng băng đi trong 1 giây. Mỗi túi phải được thấy trong hai ảnh liên tiếp thì robot mới gắp. Tay robot không được che ảnh.

## Dạy túi và đo tốc độ băng 1

Dạy túi sau khi hiệu chuẩn, để kích thước được đo bằng mm.

1. Dừng băng 1, đặt một túi phẳng dưới camera.
2. Bước **Vật**: kéo một khung quanh túi đó.
3. **Trông giống nhau sau**: chọn **Nửa vòng**. Hai đầu túi khi đó được coi như nhau.
4. Bấm **Thêm vật**. Đặt thêm vài túi ở nhiều góc và xem khung có ôm đúng cạnh túi không.

Các túi không được chạm hay đè lên nhau. Túi dính nhau sẽ bị bỏ qua.

Bước **Đầu ra**:

1. Đánh dấu **Vật nằm trên băng tải đang chạy**.
2. Có encoder trên băng 1: chọn nó ở **Lấy vị trí băng từ**. Không có encoder thì băng phải chạy thật đều.
3. Cho băng 1 chạy ở tốc độ làm việc với vài túi trên đó, robot đứng ngoài ảnh.
4. Bấm **Đo bằng camera**, rồi **Dùng vận tốc này**. Đo lại mỗi khi đổi tốc độ băng.

Mở bước **Chạy** và kiểm tra dòng **Sẵn sàng: chương trình có thể dùng job này.**

## Dạy điểm và danh sách Box

Vào **Điều khiển**, mở **Điểm đã dạy**. Jog robot tới từng chỗ, rồi bấm nút ↻ của điểm đó. Hai băng phải đứng yên.

| Điểm | Đưa đầu hút tới đâu |
|---|---|
| `Part` | Chạm mặt trên của một túi trên băng 1. Chỉ dùng độ cao Z |
| `BeltFrom` | Một góc của vùng gắp trên băng 1 |
| `BeltTo` | Góc đối diện của vùng gắp |
| `BoxFirst` | Ô hàng 1, cột 1, ở đáy thùng |
| `BoxRowEnd` | Ô hàng 1, cột cuối, ở đáy thùng |
| `BoxLastRow` | Ô hàng cuối, cột 1, ở đáy thùng |

- Vùng gắp nên nằm sau vùng camera nhìn. Chừa một đoạn trước mép tầm với, vì robot vừa hạ xuống vừa đi theo băng.
- Để dạy điểm trong thùng, đặt thùng đúng vị trí PLC dừng nó, xếp một túi vào ô rồi hạ đầu hút chạm mặt trên túi.
- Đầu hút phải xuống tới đáy mà không chạm vách. Kiểm cả khi W ở góc 0, vì robot đặt túi ở góc này.
- Nếu chỉ có một hàng thì không cần dạy `BoxLastRow`. Nếu chỉ có một cột thì không cần dạy `BoxRowEnd`.

Sau khi dạy ba điểm góc, lưu lại các ô:

1. Mở **Chương trình**, bấm **Tạo từ…** rồi **Khay / pallet…** Khi bảng hẹp, nút này chỉ còn hình cây đũa.
2. Kiểm tra ba góc, số hàng, số cột và tên danh sách `Box`.
3. Bấm **Chỉ lưu danh sách**.

> Mỗi lần dạy lại một điểm góc của thùng, hãy lưu lại danh sách `Box`. Chương trình dùng danh sách, không dùng ba điểm góc.

Nút mũi tên **Đi tới** đưa robot thẳng tới điểm, không tránh vách thùng. Với điểm trong thùng, hãy jog lên phía trên ô đó trước rồi mới hạ xuống. Thử từng điểm ở tốc độ thấp. Khi tất cả đều đúng, mở **Chương trình** và đánh dấu **Đã kiểm trên Delta X S** dưới thanh công cụ; ở đó là tên robot của bạn. Dạy lại một điểm hoặc lưu lại danh sách sẽ bỏ dấu, vì khi đó chương trình đi tới chỗ khác.

## Chạy lần đầu

**Chạy thử** không kiểm được cell này, vì nó không chụp ảnh từ camera thật và PLC không trả lời. Hãy chạy chậm trên máy, qua hai lượt.

Trước khi chạy:

- Trạm xếp trống, băng 2 đứng yên, `Advance` tắt.
- **Cài đặt** → **An toàn**: bật **Giới hạn tốc độ** với mức thấp. Mức này vẫn phải nhanh hơn băng 1 rõ rệt để robot theo kịp túi.
- Băng 1 chạy chậm. Đổi tốc độ băng 1 thì phải đo lại tốc độ trong Vision.

Lượt 1, khoá khí:

1. Bấm **Chạy dự án**. Robot về gốc, rồi băng 2 đưa một thùng vào trạm.
2. Xem robot hạ xuống đúng giữa túi trên băng 1. Nếu robot luôn tới sau túi, tăng **Độ trễ ảnh** thêm (khoảng lệch mm ÷ tốc độ băng mm/s × 1000) ms. Nếu tới trước, giảm đi.
3. Xem đầu hút đi qua miệng thùng và xuống từng ô có chạm gì không.
4. Bấm **DỪNG** để kết thúc.

Lượt 2, mở khí:

1. Lấy thùng đang ở trạm ra, bấm **Về gốc**, rồi bấm **Chạy dự án**.
2. Xếp đầy một thùng. Kiểm hướng túi, độ cao từng lớp và lần đổi thùng.
3. Nếu lớp trên bị ép hoặc rơi, sửa `PartThickness` trong **Biến**. Nếu túi quẹt miệng thùng, tăng `CartonDepth`.
4. Tăng dần tốc độ băng và giới hạn tốc độ. Mỗi lần chỉ đổi một thứ, rồi xếp đủ một thùng.

## Vận hành, dừng và chạy lại

Hằng ngày, bấm **Vận hành** → **Mở màn hình vận hành**, chọn **Đóng gói vào thùng**, rồi **Về gốc** và **Chạy**. Màn hình cho biết số túi đã xếp, số thùng đầy và số túi trong thùng hiện tại. Tốc độ robot chỉnh được từ 50 đến 500 mm/s.

Lúc bắt đầu, trạm phải trống và băng 2 phải đứng. Chương trình luôn gọi một thùng mới trước.

Sau khi dừng giữa chừng:

1. Chờ mọi thứ đứng yên. Băng 2 có thể vẫn đang đưa thùng tới.
2. Nếu đầu hút còn ở trong thùng, lấy thùng ra trước. Lệnh về gốc không biết có vách thùng.
3. Lấy túi còn dính trên đầu hút.
4. Lấy thùng đang xếp dở ra khỏi trạm. Chương trình không nhớ thùng này đã có bao nhiêu túi.
5. Mở thiết bị PLC trong **Điều khiển**. Nếu `Advance` còn bật, hãy tắt nó.
6. Bấm **Về gốc**, rồi chạy lại.

Nếu mất kết nối, thanh lỗi hiện ở trên cùng. Kiểm tra khu vực máy, kết nối lại thiết bị, bấm **Xoá lỗi**, rồi làm sáu bước trên.

> Phần mềm không biết túi có thật sự dính vào đầu hút hay không. Nếu cần chắc chắn đủ số túi, hãy cân thùng hoặc kiểm bằng camera ở cuối dây chuyền.

## Khi có lỗi

| Thông báo | Kiểm tra |
|---|---|
| **Cần dừng băng 2 và để trạm trống khi bắt đầu.** | Lấy thùng khỏi trạm. `Box` phải tắt, `Stopped` phải bật |
| **Kiểm tra đầu ra chuyển thùng.** | `Advance` còn bật. Tắt nó, và xem PLC có tự ghi vào địa chỉ này không |
| **Thùng trước chưa rời cảm biến.** | Băng 2 không chạy, hoặc khe giữa hai thùng quá ngắn |
| **Không có phản hồi chuyển động từ băng 2.** | `Stopped` phải về 0 ngay khi băng chạy và giữ ít nhất 200 ms |
| **Hết thời gian chờ thùng mới tới cảm biến.** | Hết thùng, hoặc thời gian chờ ngắn hơn thời gian đổi thùng |
| **Băng 2 chưa xác nhận đã dừng.** | Băng chưa đứng, hoặc PLC không đưa `Stopped` lên 1 |
| **Mất thùng hoặc băng 2 không còn báo dừng.** | `Box` hoặc `Stopped` chớp trong lúc xếp. Lọc rung, kiểm tra vị trí cảm biến |
| **Robot không nâng đủ cao để qua miệng thùng.** | Hạ thấp băng 2, dùng thùng nông hơn, hoặc kiểm lại `BoxFirst` và `CartonDepth` |
| **Kiểm tra trục W và vị trí trục báo về.** | Trục W chưa bật, hoặc giới hạn góc quá hẹp |
| **Không đo được hướng cạnh.** | Dạy lại túi hình chữ nhật và chọn **Nửa vòng** |
| **Tạo lại danh sách Box với đúng số ô đã đặt.** | Lưu lại **Khay / pallet…** với đúng số hàng và số cột |
| **Kiểm tra kết nối robot, I/O và bộ điều khiển.** | Robot và PLC đều phải kết nối, và cùng là thiết bị thật |
| **Đã lâu chưa có vật để gắp.** | Chỉ là lời nhắc. Kiểm tra băng 1, camera và hai góc `BeltFrom`, `BeltTo` |

Khi robot chạy nhưng gắp chưa tốt:

| Hiện tượng | Thử |
|---|---|
| Luôn gắp lệch cùng một phía dọc băng | Đo lại tốc độ băng, rồi chỉnh **Độ trễ ảnh** |
| Lệch nhiều hơn khi gắp xa camera | Tốc độ băng chưa đúng, hoặc băng chạy không đều. Lắp encoder |
| Túi nằm xéo trong thùng | Kiểm chiều quay của W và góc `PouchAngle` |
| Bỏ sót nhiều túi | Giảm tốc độ băng, tăng khoảng cách túi, hoặc nới vùng gắp trong tầm với |
| Túi rơi khi di chuyển | Kiểm đầu hút và áp chân không, rồi giảm tốc độ robot |
