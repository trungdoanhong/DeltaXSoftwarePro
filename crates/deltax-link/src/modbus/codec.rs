//! Modbus frames, without any input or output: requests and answers as values, the bytes
//! of the protocol data unit (PDU), and the two framings (TCP with its MBAP header, RTU with
//! its CRC). Written from the Modbus Application Protocol V1.1b3 and the "over serial line"
//! and "on TCP/IP" guides; the tests use the byte examples of those documents.

use std::fmt;

/// Most bits one read may ask for (function codes 1 and 2).
pub const MAX_READ_BITS: u16 = 2000;
/// Most registers one read may ask for (function codes 3 and 4).
pub const MAX_READ_WORDS: u16 = 125;
/// Most bits one write may carry (function code 15).
pub const MAX_WRITE_BITS: u16 = 1968;
/// Most registers one write may carry (function code 16).
pub const MAX_WRITE_WORDS: u16 = 123;

/// What a client asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    ReadCoils { address: u16, count: u16 },
    ReadDiscreteInputs { address: u16, count: u16 },
    ReadHoldingRegisters { address: u16, count: u16 },
    ReadInputRegisters { address: u16, count: u16 },
    WriteCoil { address: u16, on: bool },
    WriteRegister { address: u16, value: u16 },
    WriteCoils { address: u16, values: Vec<bool> },
    WriteRegisters { address: u16, values: Vec<u16> },
}

impl Request {
    pub fn function(&self) -> u8 {
        match self {
            Request::ReadCoils { .. } => 1,
            Request::ReadDiscreteInputs { .. } => 2,
            Request::ReadHoldingRegisters { .. } => 3,
            Request::ReadInputRegisters { .. } => 4,
            Request::WriteCoil { .. } => 5,
            Request::WriteRegister { .. } => 6,
            Request::WriteCoils { .. } => 15,
            Request::WriteRegisters { .. } => 16,
        }
    }

    /// The request as PDU bytes (function code first).
    pub fn encode(&self) -> Vec<u8> {
        let mut pdu = vec![self.function()];
        match self {
            Request::ReadCoils { address, count }
            | Request::ReadDiscreteInputs { address, count }
            | Request::ReadHoldingRegisters { address, count }
            | Request::ReadInputRegisters { address, count } => {
                pdu.extend_from_slice(&address.to_be_bytes());
                pdu.extend_from_slice(&count.to_be_bytes());
            }
            Request::WriteCoil { address, on } => {
                pdu.extend_from_slice(&address.to_be_bytes());
                pdu.extend_from_slice(if *on { &[0xFF, 0x00] } else { &[0x00, 0x00] });
            }
            Request::WriteRegister { address, value } => {
                pdu.extend_from_slice(&address.to_be_bytes());
                pdu.extend_from_slice(&value.to_be_bytes());
            }
            Request::WriteCoils { address, values } => {
                pdu.extend_from_slice(&address.to_be_bytes());
                pdu.extend_from_slice(&(values.len() as u16).to_be_bytes());
                let bytes = pack_bits(values);
                pdu.push(bytes.len() as u8);
                pdu.extend_from_slice(&bytes);
            }
            Request::WriteRegisters { address, values } => {
                pdu.extend_from_slice(&address.to_be_bytes());
                pdu.extend_from_slice(&(values.len() as u16).to_be_bytes());
                pdu.push((values.len() * 2) as u8);
                for value in values {
                    pdu.extend_from_slice(&value.to_be_bytes());
                }
            }
        }
        pdu
    }

    /// Read a request from PDU bytes, as a server does. The error is the exception to
    /// answer with.
    pub fn decode(pdu: &[u8]) -> Result<Request, Exception> {
        let function = *pdu.first().ok_or(Exception::IllegalFunction)?;
        let word = |at: usize| -> Result<u16, Exception> {
            match pdu.get(at..at + 2) {
                Some(bytes) => Ok(u16::from_be_bytes([bytes[0], bytes[1]])),
                None => Err(Exception::IllegalDataValue),
            }
        };
        match function {
            1..=4 => {
                let (address, count) = (word(1)?, word(3)?);
                let most = if function <= 2 {
                    MAX_READ_BITS
                } else {
                    MAX_READ_WORDS
                };
                if count == 0 || count > most {
                    return Err(Exception::IllegalDataValue);
                }
                check_span(address, count)?;
                Ok(match function {
                    1 => Request::ReadCoils { address, count },
                    2 => Request::ReadDiscreteInputs { address, count },
                    3 => Request::ReadHoldingRegisters { address, count },
                    _ => Request::ReadInputRegisters { address, count },
                })
            }
            5 => {
                let on = match word(3)? {
                    0xFF00 => true,
                    0x0000 => false,
                    _ => return Err(Exception::IllegalDataValue),
                };
                Ok(Request::WriteCoil {
                    address: word(1)?,
                    on,
                })
            }
            6 => Ok(Request::WriteRegister {
                address: word(1)?,
                value: word(3)?,
            }),
            15 => {
                let (address, count) = (word(1)?, word(3)?);
                let bytes = *pdu.get(5).ok_or(Exception::IllegalDataValue)? as usize;
                if count == 0 || count > MAX_WRITE_BITS || bytes != (count as usize).div_ceil(8) {
                    return Err(Exception::IllegalDataValue);
                }
                check_span(address, count)?;
                let data = pdu.get(6..6 + bytes).ok_or(Exception::IllegalDataValue)?;
                Ok(Request::WriteCoils {
                    address,
                    values: unpack_bits(data, count as usize),
                })
            }
            16 => {
                let (address, count) = (word(1)?, word(3)?);
                let bytes = *pdu.get(5).ok_or(Exception::IllegalDataValue)? as usize;
                if count == 0 || count > MAX_WRITE_WORDS || bytes != count as usize * 2 {
                    return Err(Exception::IllegalDataValue);
                }
                check_span(address, count)?;
                let data = pdu.get(6..6 + bytes).ok_or(Exception::IllegalDataValue)?;
                Ok(Request::WriteRegisters {
                    address,
                    values: data
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| u16::from_be_bytes(*pair))
                        .collect(),
                })
            }
            _ => Err(Exception::IllegalFunction),
        }
    }
}

/// A block of `count` items from `address` must end inside the 16-bit address space.
fn check_span(address: u16, count: u16) -> Result<(), Exception> {
    if address as u32 + count as u32 > 0x1_0000 {
        Err(Exception::IllegalDataAddress)
    } else {
        Ok(())
    }
}

/// What a server answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Response {
    Bits(Vec<bool>),
    Words(Vec<u16>),
    /// A write was done (the answer repeats the request).
    Written,
}

impl Response {
    /// The answer to `request` as PDU bytes.
    pub fn encode(&self, request: &Request) -> Vec<u8> {
        let mut pdu = vec![request.function()];
        match (self, request) {
            (Response::Bits(bits), _) => {
                let bytes = pack_bits(bits);
                pdu.push(bytes.len() as u8);
                pdu.extend_from_slice(&bytes);
            }
            (Response::Words(words), _) => {
                pdu.push((words.len() * 2) as u8);
                for word in words {
                    pdu.extend_from_slice(&word.to_be_bytes());
                }
            }
            (Response::Written, Request::WriteCoils { address, values }) => {
                pdu.extend_from_slice(&address.to_be_bytes());
                pdu.extend_from_slice(&(values.len() as u16).to_be_bytes());
            }
            (Response::Written, Request::WriteRegisters { address, values }) => {
                pdu.extend_from_slice(&address.to_be_bytes());
                pdu.extend_from_slice(&(values.len() as u16).to_be_bytes());
            }
            // A single write is answered with the request itself.
            (Response::Written, single) => return single.encode(),
        }
        pdu
    }

    /// Read the answer to `request` from PDU bytes, as a client does.
    pub fn decode(request: &Request, pdu: &[u8]) -> Result<Response, Fault> {
        let function = *pdu.first().ok_or(Fault::Malformed("an empty answer"))?;
        if function == request.function() | 0x80 {
            let code = *pdu
                .get(1)
                .ok_or(Fault::Malformed("an exception without a code"))?;
            return Err(Fault::Exception(Exception::from_code(code)));
        }
        if function != request.function() {
            return Err(Fault::Malformed("an answer to another function"));
        }
        match request {
            Request::ReadCoils { count, .. } | Request::ReadDiscreteInputs { count, .. } => {
                let bytes = *pdu.get(1).ok_or(Fault::Malformed("a short answer"))? as usize;
                let data = pdu
                    .get(2..2 + bytes)
                    .ok_or(Fault::Malformed("a short answer"))?;
                if bytes != (*count as usize).div_ceil(8) {
                    return Err(Fault::Malformed("another number of bits than asked"));
                }
                Ok(Response::Bits(unpack_bits(data, *count as usize)))
            }
            Request::ReadHoldingRegisters { count, .. }
            | Request::ReadInputRegisters { count, .. } => {
                let bytes = *pdu.get(1).ok_or(Fault::Malformed("a short answer"))? as usize;
                let data = pdu
                    .get(2..2 + bytes)
                    .ok_or(Fault::Malformed("a short answer"))?;
                if bytes != *count as usize * 2 {
                    return Err(Fault::Malformed("another number of registers than asked"));
                }
                Ok(Response::Words(
                    data.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| u16::from_be_bytes(*pair))
                        .collect(),
                ))
            }
            _ => {
                if pdu.len() < 5 {
                    return Err(Fault::Malformed("a short answer"));
                }
                Ok(Response::Written)
            }
        }
    }
}

/// How long the PDU of an answer is, told from its first bytes; `None` while more bytes are
/// needed to tell. RTU frames carry no length, so the reader of a serial line needs this.
pub fn response_pdu_len(head: &[u8]) -> Option<usize> {
    let function = *head.first()?;
    if function & 0x80 != 0 {
        return Some(2);
    }
    match function {
        1..=4 => head.get(1).map(|bytes| 2 + *bytes as usize),
        5 | 6 | 15 | 16 => Some(5),
        // Unknown function: the caller gives up on its own time limit.
        _ => None,
    }
}

/// How long the PDU of a request is, told from its first bytes (for an RTU server).
pub fn request_pdu_len(head: &[u8]) -> Option<usize> {
    match *head.first()? {
        1..=6 => Some(5),
        15 | 16 => head.get(5).map(|bytes| 6 + *bytes as usize),
        _ => None,
    }
}

fn pack_bits(bits: &[bool]) -> Vec<u8> {
    let mut bytes = vec![0u8; bits.len().div_ceil(8)];
    for (index, bit) in bits.iter().enumerate() {
        if *bit {
            bytes[index / 8] |= 1 << (index % 8);
        }
    }
    bytes
}

fn unpack_bits(bytes: &[u8], count: usize) -> Vec<bool> {
    (0..count)
        .map(|index| bytes[index / 8] & (1 << (index % 8)) != 0)
        .collect()
}

/// A refusal a Modbus server answers with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exception {
    IllegalFunction,
    IllegalDataAddress,
    IllegalDataValue,
    ServerDeviceFailure,
    ServerDeviceBusy,
    Other(u8),
}

impl Exception {
    pub fn code(self) -> u8 {
        match self {
            Exception::IllegalFunction => 1,
            Exception::IllegalDataAddress => 2,
            Exception::IllegalDataValue => 3,
            Exception::ServerDeviceFailure => 4,
            Exception::ServerDeviceBusy => 6,
            Exception::Other(code) => code,
        }
    }

    pub fn from_code(code: u8) -> Self {
        match code {
            1 => Exception::IllegalFunction,
            2 => Exception::IllegalDataAddress,
            3 => Exception::IllegalDataValue,
            4 => Exception::ServerDeviceFailure,
            6 => Exception::ServerDeviceBusy,
            other => Exception::Other(other),
        }
    }

    /// The exception as PDU bytes, answering a request with `function`.
    pub fn encode(self, function: u8) -> Vec<u8> {
        vec![function | 0x80, self.code()]
    }
}

impl fmt::Display for Exception {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Exception::IllegalFunction => {
                write!(f, "exception 1: the device does not know this function")
            }
            Exception::IllegalDataAddress => {
                write!(f, "exception 2: the device has nothing at this address")
            }
            Exception::IllegalDataValue => {
                write!(f, "exception 3: the device does not accept this value")
            }
            Exception::ServerDeviceFailure => write!(f, "exception 4: the device failed"),
            Exception::ServerDeviceBusy => write!(f, "exception 6: the device is busy"),
            Exception::Other(code) => write!(f, "exception {code}"),
        }
    }
}

/// Why an answer could not be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The device refused.
    Exception(Exception),
    /// The bytes are not a Modbus answer to the request.
    Malformed(&'static str),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::Exception(exception) => write!(f, "{exception}"),
            Fault::Malformed(what) => write!(f, "the device sent {what}"),
        }
    }
}

// ───────────────────────────── TCP framing ─────────────────────────────

/// Bytes of the MBAP header: transaction (2), protocol (2), length (2), unit (1).
pub const MBAP_LEN: usize = 7;

/// One Modbus TCP frame.
pub fn tcp_frame(transaction: u16, unit: u8, pdu: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(MBAP_LEN + pdu.len());
    frame.extend_from_slice(&transaction.to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&((pdu.len() + 1) as u16).to_be_bytes());
    frame.push(unit);
    frame.extend_from_slice(pdu);
    frame
}

/// The header of a Modbus TCP frame: transaction, unit and how many PDU bytes follow.
/// `None` when it is not Modbus (another protocol id, an impossible length).
pub fn tcp_header(header: &[u8; MBAP_LEN]) -> Option<(u16, u8, usize)> {
    let transaction = u16::from_be_bytes([header[0], header[1]]);
    let protocol = u16::from_be_bytes([header[2], header[3]]);
    let length = u16::from_be_bytes([header[4], header[5]]) as usize;
    // A PDU is at most 253 bytes.
    if protocol != 0 || !(2..=254).contains(&length) {
        return None;
    }
    Some((transaction, header[6], length - 1))
}

// ───────────────────────────── RTU framing ─────────────────────────────

/// CRC-16/MODBUS of `data`.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for byte in data {
        crc ^= *byte as u16;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// One Modbus RTU frame: unit, PDU, CRC (low byte first).
pub fn rtu_frame(unit: u8, pdu: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(pdu.len() + 3);
    frame.push(unit);
    frame.extend_from_slice(pdu);
    let crc = crc16(&frame);
    frame.extend_from_slice(&crc.to_le_bytes());
    frame
}

/// The unit and PDU of a whole RTU frame, when its CRC is right.
pub fn rtu_unframe(frame: &[u8]) -> Option<(u8, &[u8])> {
    if frame.len() < 4 {
        return None;
    }
    let (body, crc) = frame.split_at(frame.len() - 2);
    if crc16(body).to_le_bytes() != [crc[0], crc[1]] {
        return None;
    }
    Some((body[0], &body[1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The examples of the Modbus Application Protocol specification, section 6.
    #[test]
    fn requests_match_the_examples_of_the_specification() {
        let cases: [(Request, &[u8]); 8] = [
            (
                Request::ReadCoils {
                    address: 19,
                    count: 19,
                },
                &[0x01, 0x00, 0x13, 0x00, 0x13],
            ),
            (
                Request::ReadDiscreteInputs {
                    address: 196,
                    count: 22,
                },
                &[0x02, 0x00, 0xC4, 0x00, 0x16],
            ),
            (
                Request::ReadHoldingRegisters {
                    address: 107,
                    count: 3,
                },
                &[0x03, 0x00, 0x6B, 0x00, 0x03],
            ),
            (
                Request::ReadInputRegisters {
                    address: 8,
                    count: 1,
                },
                &[0x04, 0x00, 0x08, 0x00, 0x01],
            ),
            (
                Request::WriteCoil {
                    address: 172,
                    on: true,
                },
                &[0x05, 0x00, 0xAC, 0xFF, 0x00],
            ),
            (
                Request::WriteRegister {
                    address: 1,
                    value: 3,
                },
                &[0x06, 0x00, 0x01, 0x00, 0x03],
            ),
            (
                Request::WriteCoils {
                    address: 19,
                    values: [
                        true, false, true, true, false, false, true, true, true, false,
                    ]
                    .to_vec(),
                },
                &[0x0F, 0x00, 0x13, 0x00, 0x0A, 0x02, 0xCD, 0x01],
            ),
            (
                Request::WriteRegisters {
                    address: 1,
                    values: vec![0x000A, 0x0102],
                },
                &[0x10, 0x00, 0x01, 0x00, 0x02, 0x04, 0x00, 0x0A, 0x01, 0x02],
            ),
        ];
        for (request, bytes) in cases {
            assert_eq!(request.encode(), bytes, "{request:?}");
            assert_eq!(Request::decode(bytes), Ok(request));
        }
    }

    #[test]
    fn answers_match_the_examples_of_the_specification() {
        // Read coils 20–38: CD 6B 05.
        let request = Request::ReadCoils {
            address: 19,
            count: 19,
        };
        let answer = Response::decode(&request, &[0x01, 0x03, 0xCD, 0x6B, 0x05]).unwrap();
        let Response::Bits(bits) = &answer else {
            panic!("{answer:?}")
        };
        // Coils 27–20 are 1100 1101: coil 20 is the lowest bit.
        assert_eq!(
            &bits[..8],
            [true, false, true, true, false, false, true, true]
        );
        assert_eq!(bits.len(), 19);
        assert_eq!(answer.encode(&request), [0x01, 0x03, 0xCD, 0x6B, 0x05]);

        // Read holding registers 108–110: 555, 0, 100.
        let request = Request::ReadHoldingRegisters {
            address: 107,
            count: 3,
        };
        let bytes = [0x03, 0x06, 0x02, 0x2B, 0x00, 0x00, 0x00, 0x64];
        assert_eq!(
            Response::decode(&request, &bytes),
            Ok(Response::Words(vec![555, 0, 100]))
        );
        assert_eq!(Response::Words(vec![555, 0, 100]).encode(&request), bytes);

        // Writes are answered with the address and the count (or the request itself).
        let request = Request::WriteRegisters {
            address: 1,
            values: vec![10, 258],
        };
        assert_eq!(
            Response::Written.encode(&request),
            [0x10, 0x00, 0x01, 0x00, 0x02]
        );
        let request = Request::WriteCoil {
            address: 172,
            on: true,
        };
        assert_eq!(Response::Written.encode(&request), request.encode());
        assert_eq!(
            Response::decode(&request, &request.encode()),
            Ok(Response::Written)
        );
    }

    #[test]
    fn exceptions_and_wrong_answers_are_told_apart() {
        let request = Request::ReadCoils {
            address: 0,
            count: 1,
        };
        assert_eq!(
            Response::decode(&request, &[0x81, 0x02]),
            Err(Fault::Exception(Exception::IllegalDataAddress))
        );
        assert_eq!(Exception::IllegalDataAddress.encode(1), [0x81, 0x02]);
        assert!(matches!(
            Response::decode(&request, &[0x03, 0x02, 0x00, 0x01]),
            Err(Fault::Malformed(_))
        ));
        assert!(matches!(
            Response::decode(&request, &[0x01, 0x02, 0x00, 0x01]),
            Err(Fault::Malformed(_))
        ));
        assert!(matches!(
            Response::decode(&request, &[]),
            Err(Fault::Malformed(_))
        ));
    }

    #[test]
    fn a_server_refuses_what_the_specification_forbids() {
        // No items, too many items, past the end of the address space.
        assert_eq!(
            Request::decode(&[0x03, 0x00, 0x00, 0x00, 0x00]),
            Err(Exception::IllegalDataValue)
        );
        assert_eq!(
            Request::decode(&[0x03, 0x00, 0x00, 0x00, 0x7E]),
            Err(Exception::IllegalDataValue)
        );
        assert_eq!(
            Request::decode(&[0x03, 0xFF, 0xFF, 0x00, 0x02]),
            Err(Exception::IllegalDataAddress)
        );
        assert_eq!(
            Request::decode(&[0x05, 0x00, 0x00, 0x12, 0x34]),
            Err(Exception::IllegalDataValue)
        );
        assert_eq!(
            Request::decode(&[0x2B, 0x0E]),
            Err(Exception::IllegalFunction)
        );
        assert_eq!(
            Request::decode(&[0x03, 0x00]),
            Err(Exception::IllegalDataValue)
        );
    }

    #[test]
    fn rtu_frames_carry_the_crc_low_byte_first() {
        // Well-known frame: read 10 holding registers from 0 of unit 1.
        let frame = rtu_frame(1, &[0x03, 0x00, 0x00, 0x00, 0x0A]);
        assert_eq!(frame, [0x01, 0x03, 0x00, 0x00, 0x00, 0x0A, 0xC5, 0xCD]);
        assert_eq!(
            rtu_unframe(&frame),
            Some((1, &[0x03, 0x00, 0x00, 0x00, 0x0A][..]))
        );
        // The check value of CRC-16/MODBUS.
        assert_eq!(crc16(b"123456789"), 0x4B37);
        let mut broken = frame.clone();
        broken[3] ^= 1;
        assert_eq!(rtu_unframe(&broken), None);
        assert_eq!(rtu_unframe(&[1, 2, 3]), None);
    }

    #[test]
    fn tcp_frames_carry_the_mbap_header() {
        // The example of the Modbus messaging on TCP/IP guide: read one register at 4.
        let frame = tcp_frame(0x1501, 0xFF, &[0x03, 0x00, 0x04, 0x00, 0x01]);
        assert_eq!(
            frame,
            [0x15, 0x01, 0x00, 0x00, 0x00, 0x06, 0xFF, 0x03, 0x00, 0x04, 0x00, 0x01]
        );
        let header: [u8; MBAP_LEN] = frame[..MBAP_LEN].try_into().unwrap();
        assert_eq!(tcp_header(&header), Some((0x1501, 0xFF, 5)));
        // Another protocol, or a length no PDU has.
        assert_eq!(tcp_header(&[0, 1, 0, 1, 0, 6, 1]), None);
        assert_eq!(tcp_header(&[0, 1, 0, 0, 0, 1, 1]), None);
        assert_eq!(tcp_header(&[0, 1, 0, 0, 1, 0, 1]), None);
    }

    #[test]
    fn the_length_of_an_rtu_frame_is_told_from_its_head() {
        assert_eq!(response_pdu_len(&[0x03]), None);
        assert_eq!(response_pdu_len(&[0x03, 0x06]), Some(8));
        assert_eq!(response_pdu_len(&[0x83]), Some(2));
        assert_eq!(response_pdu_len(&[0x10]), Some(5));
        assert_eq!(request_pdu_len(&[0x03]), Some(5));
        assert_eq!(request_pdu_len(&[0x10, 0, 1, 0, 2]), None);
        assert_eq!(request_pdu_len(&[0x10, 0, 1, 0, 2, 4]), Some(10));
    }
}
