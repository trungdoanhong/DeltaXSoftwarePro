// The GScript checker's messages in Vietnamese, by code. The core writes them in English (AI
// assistants and logs read that); the app looks the Vietnamese up here.
// An entry is a sentence, or a pattern that picks the names and numbers out of the English
// message, with {1}, {2}… in the sentence. A code or a wording that is not here stays English.
// OWNER: ui-program.
import type { Diagnostic, Language } from "../api/types";
import { getLanguage } from ".";

type Entry = string | readonly [RegExp, string];

/** The one sentence the built-in commands share (GS1910 to GS1918). */
const ARGUMENTS: Entry = [/^(\S+) expects (\d+) to (\d+) .*found (\d+)/, "{1} cần từ {2} đến {3} đối số có giá trị; đang có {4}."];

export const DIAGNOSTICS_VI: Record<string, Entry> = {
  GS1001: "Dấu ngoặc chưa đóng.",
  GS1002: "Dấu ngoặc đóng thừa.",
  GS1003: "Chuỗi chữ thiếu dấu ngoặc kép đóng.",
  GS1004: [/^(\S+) block/, "Khối {1} chưa được đóng."],
  GS1101: [/line N(\d+)/, "Số dòng N{1} bị trùng."],
  GS1201: "IF thiếu điều kiện.",
  GS1202: [/^(\S+) is not/, "{1} không nằm trong khối IF."],
  GS1203: "Một khối IF chỉ có một ELSE.",
  GS1204: "ELIF không được đứng sau ELSE.",
  GS1205: "ENDIF không có IF tương ứng.",
  GS1206: "ELIF thiếu điều kiện.",
  GS1207: [/more than (\d+)/, "IF … THEN nối quá {1} lần trên một dòng."],
  GS1301: "Câu lệnh FOR viết chưa đủ.",
  GS1302: "ENDFOR không có FOR tương ứng.",
  GS1310: "WHILE thiếu điều kiện.",
  GS1311: "ENDWHILE không có WHILE tương ứng.",
  GS1312: [/^(\S+) can/, "{1} chỉ dùng được trong FOR hoặc WHILE."],
  GS1320: "SWITCH cần một giá trị.",
  GS1321: "CASE không nằm trong khối SWITCH.",
  GS1322: "CASE cần một giá trị.",
  GS1323: "CASE không được đứng sau DEFAULT.",
  GS1324: "DEFAULT không nằm trong khối SWITCH.",
  GS1325: "Một khối SWITCH chỉ có một DEFAULT.",
  GS1326: "ENDSWITCH không có SWITCH tương ứng.",
  GS1401: "FUNCTION cần một tên hợp lệ.",
  GS1402: [/'(.+?)'/, "Hàm “{1}” bị khai báo hai lần."],
  GS1403: "Không khai báo FUNCTION bên trong FUNCTION khác.",
  GS1404: "ENDFUNCTION không có FUNCTION tương ứng.",
  GS1410: "LOCAL chỉ dùng được trong FUNCTION.",
  GS1411: "LOCAL cần một tên biến đơn giản.",
  GS1412: [/^Function (\S+) cannot/, "Không gọi được hàm {1} bên trong biểu thức. Hãy gọi hàm trên một dòng riêng: #Result = #{1}(...), rồi dùng #Result."],
  GS1413: [/^Function (\S+) expects (\d+).*received (\d+)/, "Hàm {1} cần {2} đối số, đang nhận {3}."],
  GS1501: "LABEL cần một tên hợp lệ.",
  GS1502: [/'(.+?)'/, "Nhãn “{1}” bị trùng."],
  GS1503: "JUMP cần tên nhãn.",
  GS1504: [/'(.+?)'/, "Không có nhãn “{1}”."],
  GS1601: "GOTO cần một số dòng N.",
  GS1602: [/target N(\S+) does/, "Không có dòng N{1} để GOTO tới."],
  GS1603: "Lệnh nhảy đi qua ranh giới của một khối lệnh, vòng lặp, hàm hoặc chương trình con.",
  GS1701: [/subprogram O(.+)\.$/, "Chương trình con O{1} bị trùng."],
  GS1702: [/'(.+?)'/, "Không có lệnh hay chương trình con “{1}” cho M98."],
  GS1703: "M98 cần tên lệnh hoặc chương trình con.",
  GS1704: "Chương trình con thiếu M99 ở cuối.",
  GS1801: "SELECT cần một thiết bị cụ thể, ví dụ robot0.",
  GS1802: [/'(.+?)'/, "Tên thiết bị “{1}” không hợp lệ."],
  GS1901: "Phép gán biến thiếu giá trị.",
  GS1910: ARGUMENTS,
  GS1911: ARGUMENTS,
  GS1912: ARGUMENTS,
  GS1913: ARGUMENTS,
  GS1914: ARGUMENTS,
  GS1915: ARGUMENTS,
  GS1916: ARGUMENTS,
  GS1917: ARGUMENTS,
  GS1918: ARGUMENTS,
  GS1921: [/call to (\S+)\. /, "Lệnh gọi {1} viết sai. Hãy viết tên(đối số)."],
  GS1922: [/'(.+?)'/, "Không có hàm hay chương trình con “{1}”."],
  GS1923: [/'(.+?)'/, "Chương trình con “{1}” không nhận đối số. Hãy dùng FUNCTION khi cần tham số."],
  GS2001: "Chương trình không có dòng lệnh nào để chạy.",
  GS2101: "Các số dòng N không tăng dần.",
  GS2901: "Đổi thẳng IsPicked bỏ qua việc giữ chỗ vật: hai robot có thể cùng gắp một vật.",
  GS2902: [/^(\S+) is a legacy/, "{1} là cờ của chương trình cũ, không còn tác dụng."],
  GS2903: "Dòng này dùng một lệnh chưa có trong phiên bản này. Chương trình sẽ dừng với lỗi khi chạy tới đây.",
};

/** A diagnostic in the app's language: English when there is no Vietnamese for this wording. */
export function diagnosticText(d: Pick<Diagnostic, "code" | "message">, lang: Language = getLanguage()): string {
  const entry = lang === "vi" ? DIAGNOSTICS_VI[d.code] : undefined;
  if (entry === undefined) return d.message;
  if (typeof entry === "string") return entry;
  const found = entry[0].exec(d.message);
  return found ? entry[1].replace(/\{(\d)\}/g, (_, n) => found[Number(n)] ?? "") : d.message;
}
