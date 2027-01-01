use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::copy::{enable_readahead, random_bytes_16, read_exact_retry, write_all_retry};
use crate::error::{Error, Result};
use crate::progress::CancelToken;

pub const WIM_MAGIC: &[u8; 8] = b"MSWIM\0\0\0";
pub const WIM_HEADER_SIZE: u32 = 208;
pub const WIM_VERSION_STANDARD: u32 = 0x0001_0D00;
pub const WIM_VERSION_SOLID: u32 = 0x0000_0E00;
pub const LOOKUP_ENTRY_SIZE: usize = 50;

pub const WIM_HDR_FLAG_COMPRESSION: u32 = 0x0000_0002;
pub const WIM_HDR_FLAG_READONLY: u32 = 0x0000_0004;
pub const WIM_HDR_FLAG_SPANNED: u32 = 0x0000_0008;
pub const WIM_HDR_FLAG_RESOURCE_ONLY: u32 = 0x0000_0010;
pub const WIM_HDR_FLAG_METADATA_ONLY: u32 = 0x0000_0020;
pub const WIM_HDR_FLAG_WRITE_IN_PROGRESS: u32 = 0x0000_0040;

pub const RESHDR_FLAG_FREE: u8 = 0x01;
pub const RESHDR_FLAG_METADATA: u8 = 0x02;
pub const RESHDR_FLAG_COMPRESSED: u8 = 0x04;
pub const RESHDR_FLAG_SPANNED: u8 = 0x08;
pub const RESHDR_FLAG_SOLID: u8 = 0x10;

pub const FAT32_MAX_FILE_SIZE: u64 = u32::MAX as u64;
pub const SWM_SLICE_SAFETY_MARGIN: u64 = 64 * 1024 * 1024;
pub const DEFAULT_SWM_MAX_PART_SIZE: u64 = FAT32_MAX_FILE_SIZE - SWM_SLICE_SAFETY_MARGIN;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResHdr {
    pub size_in_wim: u64,
    pub flags: u8,
    pub offset_in_wim: u64,
    pub uncompressed_size: u64,
}

impl ResHdr {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 24 {
            return Err(Error::Wim("truncated resource header".to_string()));
        }
        let mut size_buf = [0u8; 8];
        size_buf[..7].copy_from_slice(&bytes[..7]);
        Ok(Self {
            size_in_wim: u64::from_le_bytes(size_buf),
            flags: bytes[7],
            offset_in_wim: u64::from_le_bytes(bytes[8..16].try_into().unwrap()),
            uncompressed_size: u64::from_le_bytes(bytes[16..24].try_into().unwrap()),
        })
    }

    pub fn to_bytes(self) -> [u8; 24] {
        let mut out = [0u8; 24];
        let size_bytes = self.size_in_wim.to_le_bytes();
        out[..7].copy_from_slice(&size_bytes[..7]);
        out[7] = self.flags;
        out[8..16].copy_from_slice(&self.offset_in_wim.to_le_bytes());
        out[16..24].copy_from_slice(&self.uncompressed_size.to_le_bytes());
        out
    }

    pub fn is_zero(self) -> bool {
        self.size_in_wim == 0 && self.offset_in_wim == 0 && self.uncompressed_size == 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WimHeader {
    pub wim_version: u32,
    pub flags: u32,
    pub chunk_size: u32,
    pub guid: [u8; 16],
    pub part_number: u16,
    pub total_parts: u16,
    pub image_count: u32,
    pub blob_table_reshdr: ResHdr,
    pub xml_data_reshdr: ResHdr,
    pub boot_metadata_reshdr: ResHdr,
    pub boot_idx: u32,
    pub integrity_table_reshdr: ResHdr,
}

impl WimHeader {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < WIM_HEADER_SIZE as usize {
            return Err(Error::Wim("truncated WIM header".to_string()));
        }
        if &bytes[0..8] != WIM_MAGIC {
            return Err(Error::Wim("invalid WIM magic (expected MSWIM)".to_string()));
        }
        let hdr_size = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        if hdr_size != WIM_HEADER_SIZE {
            return Err(Error::Wim(format!(
                "unsupported WIM header size {hdr_size} (expected {WIM_HEADER_SIZE})"
            )));
        }
        let mut guid = [0u8; 16];
        guid.copy_from_slice(&bytes[0x18..0x28]);

        Ok(Self {
            wim_version: u32::from_le_bytes(bytes[0x0c..0x10].try_into().unwrap()),
            flags: u32::from_le_bytes(bytes[0x10..0x14].try_into().unwrap()),
            chunk_size: u32::from_le_bytes(bytes[0x14..0x18].try_into().unwrap()),
            guid,
            part_number: u16::from_le_bytes(bytes[0x28..0x2a].try_into().unwrap()),
            total_parts: u16::from_le_bytes(bytes[0x2a..0x2c].try_into().unwrap()),
            image_count: u32::from_le_bytes(bytes[0x2c..0x30].try_into().unwrap()),
            blob_table_reshdr: ResHdr::from_bytes(&bytes[0x30..0x48])?,
            xml_data_reshdr: ResHdr::from_bytes(&bytes[0x48..0x60])?,
            boot_metadata_reshdr: ResHdr::from_bytes(&bytes[0x60..0x78])?,
            boot_idx: u32::from_le_bytes(bytes[0x78..0x7c].try_into().unwrap()),
            integrity_table_reshdr: ResHdr::from_bytes(&bytes[0x7c..0x94])?,
        })
    }

    pub fn to_bytes(&self) -> [u8; WIM_HEADER_SIZE as usize] {
        let mut out = [0u8; WIM_HEADER_SIZE as usize];
        out[0..8].copy_from_slice(WIM_MAGIC);
        out[8..12].copy_from_slice(&WIM_HEADER_SIZE.to_le_bytes());
        out[0x0c..0x10].copy_from_slice(&self.wim_version.to_le_bytes());
        out[0x10..0x14].copy_from_slice(&self.flags.to_le_bytes());
        out[0x14..0x18].copy_from_slice(&self.chunk_size.to_le_bytes());
        out[0x18..0x28].copy_from_slice(&self.guid);
        out[0x28..0x2a].copy_from_slice(&self.part_number.to_le_bytes());
        out[0x2a..0x2c].copy_from_slice(&self.total_parts.to_le_bytes());
        out[0x2c..0x30].copy_from_slice(&self.image_count.to_le_bytes());
        out[0x30..0x48].copy_from_slice(&self.blob_table_reshdr.to_bytes());
        out[0x48..0x60].copy_from_slice(&self.xml_data_reshdr.to_bytes());
        out[0x60..0x78].copy_from_slice(&self.boot_metadata_reshdr.to_bytes());
        out[0x78..0x7c].copy_from_slice(&self.boot_idx.to_le_bytes());
        out[0x7c..0x94].copy_from_slice(&self.integrity_table_reshdr.to_bytes());
        out
    }

    pub fn is_solid(&self) -> bool {
        self.wim_version == WIM_VERSION_SOLID
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookupEntry {
    pub reshdr: ResHdr,
    pub part_number: u16,
    pub refcnt: u32,
    pub sha1: [u8; 20],
}

impl LookupEntry {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < LOOKUP_ENTRY_SIZE {
            return Err(Error::Wim("truncated lookup table entry".to_string()));
        }
        let mut sha1 = [0u8; 20];
        sha1.copy_from_slice(&bytes[0x1e..0x32]);
        Ok(Self {
            reshdr: ResHdr::from_bytes(&bytes[0..24])?,
            part_number: u16::from_le_bytes(bytes[0x18..0x1a].try_into().unwrap()),
            refcnt: u32::from_le_bytes(bytes[0x1a..0x1e].try_into().unwrap()),
            sha1,
        })
    }

    pub fn to_bytes(&self) -> [u8; LOOKUP_ENTRY_SIZE] {
        let mut out = [0u8; LOOKUP_ENTRY_SIZE];
        out[0..24].copy_from_slice(&self.reshdr.to_bytes());
        out[0x18..0x1a].copy_from_slice(&self.part_number.to_le_bytes());
        out[0x1a..0x1e].copy_from_slice(&self.refcnt.to_le_bytes());
        out[0x1e..0x32].copy_from_slice(&self.sha1);
        out
    }

    pub fn is_metadata(&self) -> bool {
        self.reshdr.flags & RESHDR_FLAG_METADATA != 0
    }

    pub fn is_solid(&self) -> bool {
        self.reshdr.flags & RESHDR_FLAG_SOLID != 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WimImageInfo {
    pub index: u32,
    pub name: Option<String>,
    pub installation_type: Option<String>,
}

#[derive(Clone, Debug)]
pub struct WimInfo {
    pub header: WimHeader,
    pub entries: Vec<LookupEntry>,
    pub xml: String,
    pub images: Vec<WimImageInfo>,
    pub has_solid_entries: bool,
}

impl WimInfo {
    pub fn is_solid(&self) -> bool {
        self.header.is_solid() || self.has_solid_entries
    }
}

pub fn inspect_wim(path: &Path) -> Result<WimInfo> {
    let mut file = File::open(path)?;
    let mut hdr_bytes = [0u8; WIM_HEADER_SIZE as usize];
    file.read_exact(&mut hdr_bytes)?;
    let header = WimHeader::from_bytes(&hdr_bytes)?;

    if header.total_parts > 1 {
        return Err(Error::UnsupportedWim(
            "source WIM is already split across multiple parts".to_string(),
        ));
    }

    let entries = read_lookup_table(&mut file, &header.blob_table_reshdr)?;
    let has_solid_entries = entries.iter().any(LookupEntry::is_solid);
    let xml = read_xml_utf16le(&mut file, &header.xml_data_reshdr)?;
    let images = parse_image_infos(&xml);

    Ok(WimInfo {
        header,
        entries,
        xml,
        images,
        has_solid_entries,
    })
}

fn read_lookup_table(file: &mut File, reshdr: &ResHdr) -> Result<Vec<LookupEntry>> {
    if reshdr.is_zero() {
        return Ok(Vec::new());
    }
    if reshdr.flags & RESHDR_FLAG_COMPRESSED != 0 {
        return Err(Error::UnsupportedWim(
            "compressed WIM lookup table is not supported in pure Rust v1; use --fs exfat"
                .to_string(),
        ));
    }
    if reshdr.size_in_wim as usize % LOOKUP_ENTRY_SIZE != 0 {
        return Err(Error::Wim(format!(
            "lookup table size {} is not a multiple of {LOOKUP_ENTRY_SIZE}",
            reshdr.size_in_wim
        )));
    }
    let count = reshdr.size_in_wim as usize / LOOKUP_ENTRY_SIZE;
    let mut raw = vec![0u8; reshdr.size_in_wim as usize];
    file.seek(SeekFrom::Start(reshdr.offset_in_wim))?;
    file.read_exact(&mut raw)?;

    let mut entries = Vec::with_capacity(count);
    for chunk in raw.chunks_exact(LOOKUP_ENTRY_SIZE) {
        entries.push(LookupEntry::from_bytes(chunk)?);
    }
    Ok(entries)
}

fn read_xml_utf16le(file: &mut File, reshdr: &ResHdr) -> Result<String> {
    if reshdr.is_zero() {
        return Ok(String::new());
    }
    if reshdr.flags & RESHDR_FLAG_COMPRESSED != 0 {
        return Err(Error::UnsupportedWim(
            "compressed WIM XML metadata is not supported in pure Rust v1".to_string(),
        ));
    }
    if reshdr.size_in_wim % 2 != 0 {
        return Err(Error::Wim("WIM XML byte length is not even".to_string()));
    }
    let mut raw = vec![0u8; reshdr.size_in_wim as usize];
    file.seek(SeekFrom::Start(reshdr.offset_in_wim))?;
    file.read_exact(&mut raw)?;
    decode_utf16le(&raw)
}

pub fn decode_utf16le(raw: &[u8]) -> Result<String> {
    let mut units = Vec::with_capacity(raw.len() / 2);
    for pair in raw.chunks_exact(2) {
        units.push(u16::from_le_bytes([pair[0], pair[1]]));
    }
    let slice = if units.first() == Some(&0xFEFF) {
        &units[1..]
    } else {
        &units[..]
    };
    String::from_utf16(slice).map_err(|_| Error::Wim("invalid UTF-16LE XML data".to_string()))
}

pub fn encode_utf16le_with_bom(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + text.len() * 2);
    out.extend_from_slice(&0xFEFFu16.to_le_bytes());
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

pub fn parse_image_infos(xml: &str) -> Vec<WimImageInfo> {
    let mut images = Vec::new();
    let mut search = xml;
    let mut fallback_idx = 1u32;
    while let Some(start) = find_tag_start_ascii_ci(search, "<IMAGE") {
        let after_start = &search[start..];
        let Some(open_end) = after_start.find('>') else {
            break;
        };
        let open_tag = &after_start[..=open_end];
        let body_start = &after_start[open_end + 1..];
        let Some(close) = find_tag_start_ascii_ci(body_start, "</IMAGE>") else {
            break;
        };
        let body = &body_start[..close];
        let index = parse_attr_u32(open_tag, "INDEX").unwrap_or(fallback_idx);
        fallback_idx = index.saturating_add(1);
        let name = extract_element_text(body, "NAME");
        let installation_type = extract_element_text(body, "INSTALLATIONTYPE");
        images.push(WimImageInfo {
            index,
            name,
            installation_type,
        });
        search = &body_start[close + "</IMAGE>".len()..];
    }
    images
}

/// Replaces every `<INSTALLATIONTYPE>...</INSTALLATIONTYPE>` value with `new_value`.
/// Returns `(updated_xml, replaced_count)`.
pub fn patch_installation_type(xml: &str, new_value: &str) -> (String, usize) {
    let mut out = String::with_capacity(xml.len() + 32);
    let mut rest = xml;
    let mut changed = 0usize;

    while let Some(open_pos) = find_tag_start_ascii_ci(rest, "<INSTALLATIONTYPE>") {
        out.push_str(&rest[..open_pos]);
        let after_open = &rest[open_pos + "<INSTALLATIONTYPE>".len()..];
        let Some(close_pos) = find_tag_start_ascii_ci(after_open, "</INSTALLATIONTYPE>") else {
            out.push_str(&rest[open_pos..]);
            return (out, changed);
        };
        let open_slice = &rest[open_pos..open_pos + "<INSTALLATIONTYPE>".len()];
        let close_slice =
            &after_open[close_pos..close_pos + "</INSTALLATIONTYPE>".len()];
        let current_val = &after_open[..close_pos];
        out.push_str(open_slice);
        if current_val.trim() != new_value {
            out.push_str(new_value);
            changed += 1;
        } else {
            out.push_str(current_val);
        }
        out.push_str(close_slice);
        rest = &after_open[close_pos + "</INSTALLATIONTYPE>".len()..];
    }
    out.push_str(rest);
    (out, changed)
}

fn find_tag_start_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    for i in 0..=(h.len() - n.len()) {
        if h[i..i + n.len()].eq_ignore_ascii_case(n) {
            return Some(i);
        }
    }
    None
}

fn parse_attr_u32(tag: &str, attr_name: &str) -> Option<u32> {
    let pos = find_tag_start_ascii_ci(tag, attr_name)?;
    let after = tag[pos + attr_name.len()..].trim_start();
    let after_eq = after.strip_prefix('=')?.trim_start();
    let quote = after_eq.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let val_start = &after_eq[quote.len_utf8()..];
    let val_end = val_start.find(quote)?;
    val_start[..val_end].trim().parse::<u32>().ok()
}

fn extract_element_text(xml: &str, tag_name: &str) -> Option<String> {
    let open = format!("<{tag_name}>");
    let close = format!("</{tag_name}>");
    let start = find_tag_start_ascii_ci(xml, &open)?;
    let after = &xml[start + open.len()..];
    let end = find_tag_start_ascii_ci(after, &close)?;
    Some(after[..end].trim().to_string())
}

#[derive(Clone, Debug)]
pub struct SplitPlan {
    pub part_count: usize,
    pub total_stream_bytes: u64,
    pub part_sizes: Vec<u64>,
    /// Indices into `WimInfo::entries` for each part (part 1 includes metadata entries first).
    pub part_entry_indices: Vec<Vec<usize>>,
}

pub fn plan_split(info: &WimInfo, max_part_size: u64) -> Result<SplitPlan> {
    if info.is_solid() {
        return Err(Error::UnsupportedWim(
            "Solid-compressed WIM/ESD files cannot be split in pure Rust. Use --fs exfat or a non-solid install.wim ISO."
                .to_string(),
        ));
    }
    if max_part_size == 0 {
        return Err(Error::InvalidInput("max_part_size must be > 0".to_string()));
    }

    let mut metadata_indices = Vec::new();
    let mut file_indices = Vec::new();
    for (idx, entry) in info.entries.iter().enumerate() {
        if entry.is_metadata() {
            metadata_indices.push(idx);
        } else {
            file_indices.push(idx);
        }
    }

    // Sort by original offset for sequential reads from the mounted ISO.
    metadata_indices.sort_by_key(|&i| info.entries[i].reshdr.offset_in_wim);
    file_indices.sort_by_key(|&i| info.entries[i].reshdr.offset_in_wim);

    let mut part_entry_indices: Vec<Vec<usize>> = vec![Vec::new()];
    let mut part_sizes: Vec<u64> = vec![0];
    let mut total_stream_bytes = 0u64;

    // Metadata always goes in part 1.
    for idx in metadata_indices {
        let sz = info.entries[idx].reshdr.size_in_wim;
        part_entry_indices[0].push(idx);
        part_sizes[0] = part_sizes[0].saturating_add(sz);
        total_stream_bytes = total_stream_bytes.saturating_add(sz);
    }

    for idx in file_indices {
        let sz = info.entries[idx].reshdr.size_in_wim;
        let current_size = *part_sizes.last().unwrap();
        let current_empty = part_entry_indices.last().unwrap().is_empty();
        if current_size.saturating_add(sz) > max_part_size && !current_empty {
            part_entry_indices.push(Vec::new());
            part_sizes.push(0);
        }
        part_entry_indices.last_mut().unwrap().push(idx);
        *part_sizes.last_mut().unwrap() = part_sizes.last().unwrap().saturating_add(sz);
        total_stream_bytes = total_stream_bytes.saturating_add(sz);
    }

    Ok(SplitPlan {
        part_count: part_entry_indices.len(),
        total_stream_bytes,
        part_sizes,
        part_entry_indices,
    })
}

pub fn swm_part_path(dest_dir: &Path, stem: &str, part_number: usize) -> PathBuf {
    if part_number == 1 {
        dest_dir.join(format!("{stem}.swm"))
    } else {
        dest_dir.join(format!("{stem}{part_number}.swm"))
    }
}

/// Splits a non-solid WIM directly from source to destination `.swm` files without temp SSD copies
/// and without re-reading output files to compute SHA-1 integrity tables.
pub fn split_wim_raw<F>(
    source_path: &Path,
    dest_dir: &Path,
    max_part_size: u64,
    patch_win11: bool,
    buffer: &mut [u8],
    cancel: &CancelToken,
    mut on_progress: F,
) -> Result<(Vec<PathBuf>, usize)>
where
    F: FnMut(u64, u64),
{
    let info = inspect_wim(source_path)?;
    let plan = plan_split(&info, max_part_size)?;

    let (xml_text, patched_count) = if patch_win11 {
        patch_installation_type(&info.xml, "Server")
    } else {
        (info.xml.clone(), 0)
    };
    let xml_bytes = encode_utf16le_with_bom(&xml_text);
    let guid = random_bytes_16()?;
    let total_parts = plan.part_count as u16;

    // Precompute final (part_number, offset_in_wim) for every entry across all parts
    // so part 1's lookup table can be written sequentially in a single pass.
    let mut updated_entries = info.entries.clone();
    let mut new_boot_metadata = ResHdr::default();
    let orig_boot_offset = info.header.boot_metadata_reshdr.offset_in_wim;

    for (p_idx, indices) in plan.part_entry_indices.iter().enumerate() {
        let part_num = (p_idx + 1) as u16;
        let mut cursor = WIM_HEADER_SIZE as u64;
        for &entry_idx in indices {
            let orig_offset = updated_entries[entry_idx].reshdr.offset_in_wim;
            let sz = updated_entries[entry_idx].reshdr.size_in_wim;
            updated_entries[entry_idx].part_number = part_num;
            updated_entries[entry_idx].reshdr.offset_in_wim = cursor;
            if part_num == 1
                && info.header.boot_idx > 0
                && !info.header.boot_metadata_reshdr.is_zero()
                && orig_offset == orig_boot_offset
                && updated_entries[entry_idx].is_metadata()
            {
                new_boot_metadata = updated_entries[entry_idx].reshdr;
            }
            cursor = cursor.saturating_add(sz);
        }
    }

    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("install");

    let mut src_file = File::open(source_path)?;
    enable_readahead(&src_file);

    let mut written_paths = Vec::with_capacity(plan.part_count);
    let mut total_copied = 0u64;
    let total_bytes = plan.total_stream_bytes;

    for (p_idx, indices) in plan.part_entry_indices.iter().enumerate() {
        let part_num = (p_idx + 1) as u16;
        let out_path = swm_part_path(dest_dir, stem, p_idx + 1);
        let raw_out = File::create(&out_path)?;
        let mut out_file = BufWriter::with_capacity(4 * 1024 * 1024, raw_out);
        let mut src_cursor = src_file.stream_position().unwrap_or(u64::MAX);

        // Write placeholder header; finalized at the end of the part.
        let placeholder = [0u8; WIM_HEADER_SIZE as usize];
        write_all_retry(&mut out_file, &placeholder)?;
        let mut out_offset = WIM_HEADER_SIZE as u64;

        for &entry_idx in indices {
            let orig_entry = &info.entries[entry_idx];
            let sz = orig_entry.reshdr.size_in_wim;
            if sz == 0 {
                continue;
            }
            copy_region(
                &mut src_file,
                &mut src_cursor,
                orig_entry.reshdr.offset_in_wim,
                sz,
                &mut out_file,
                buffer,
                cancel,
                &mut |delta| {
                    total_copied = total_copied.saturating_add(delta);
                    on_progress(total_copied.min(total_bytes), total_bytes);
                },
            )?;
            out_offset = out_offset.saturating_add(sz);
        }

        // Each part carries only the lookup table entries for blobs stored in that part
        // (matching DISM /Split-Image and wimlib split; foreign part entries cause
        // wimgapi ResExtract 0x80070216 errors during Windows Setup).
        let table_offset = out_offset;
        let mut table_bytes_len = 0u64;
        for &entry_idx in indices {
            write_all_retry(&mut out_file, &updated_entries[entry_idx].to_bytes())?;
            table_bytes_len += LOOKUP_ENTRY_SIZE as u64;
        }
        out_offset = out_offset.saturating_add(table_bytes_len);

        let xml_offset = out_offset;
        write_all_retry(&mut out_file, &xml_bytes)?;

        let mut out_flags = info.header.flags & !(WIM_HDR_FLAG_WRITE_IN_PROGRESS
            | WIM_HDR_FLAG_RESOURCE_ONLY
            | WIM_HDR_FLAG_METADATA_ONLY);
        if total_parts > 1 {
            out_flags |= WIM_HDR_FLAG_SPANNED;
        }

        let out_header = WimHeader {
            wim_version: info.header.wim_version,
            flags: out_flags,
            chunk_size: info.header.chunk_size,
            guid,
            part_number: part_num,
            total_parts,
            image_count: info.header.image_count,
            blob_table_reshdr: ResHdr {
                size_in_wim: table_bytes_len,
                flags: RESHDR_FLAG_METADATA,
                offset_in_wim: table_offset,
                uncompressed_size: table_bytes_len,
            },
            xml_data_reshdr: ResHdr {
                size_in_wim: xml_bytes.len() as u64,
                flags: RESHDR_FLAG_METADATA,
                offset_in_wim: xml_offset,
                uncompressed_size: xml_bytes.len() as u64,
            },
            boot_metadata_reshdr: if part_num == 1 {
                new_boot_metadata
            } else {
                ResHdr::default()
            },
            boot_idx: if part_num == 1 {
                info.header.boot_idx
            } else {
                0
            },
            integrity_table_reshdr: ResHdr::default(),
        };

        out_file.flush()?;
        let mut raw_out = out_file.into_inner().map_err(|e| Error::Io(e.into_error()))?;
        raw_out.seek(SeekFrom::Start(0))?;
        write_all_retry(&mut raw_out, &out_header.to_bytes())?;
        raw_out.flush()?;
        written_paths.push(out_path);
    }

    on_progress(total_bytes, total_bytes);
    Ok((written_paths, patched_count))
}

/// Copies a standalone WIM directly from ISO to destination while patching XML metadata in memory.
/// Avoids rewriting or re-reading multi-GB images on USB.
pub fn write_patched_wim_raw<F>(
    source_path: &Path,
    dest_path: &Path,
    buffer: &mut [u8],
    cancel: &CancelToken,
    mut on_progress: F,
) -> Result<(u64, usize)>
where
    F: FnMut(u64, u64),
{
    let info = inspect_wim(source_path)?;
    if info.is_solid() {
        return Err(Error::UnsupportedWim(
            "In-memory XML patching for solid WIM/ESD is not supported in pure Rust v1; disable --patch-win11."
                .to_string(),
        ));
    }

    let (xml_text, patched_count) = patch_installation_type(&info.xml, "Server");
    let xml_bytes = encode_utf16le_with_bom(&xml_text);

    // Copy original data up to the XML region, write patched XML, and zero integrity table.
    let copy_end = if info.header.xml_data_reshdr.offset_in_wim >= WIM_HEADER_SIZE as u64 {
        info.header.xml_data_reshdr.offset_in_wim
    } else {
        source_path.metadata()?.len()
    };

    let mut src_file = File::open(source_path)?;
    enable_readahead(&src_file);
    let mut src_cursor = 0u64;
    let mut out_file = BufWriter::with_capacity(4 * 1024 * 1024, File::create(dest_path)?);

    let mut copied = 0u64;
    let total = copy_end.saturating_add(xml_bytes.len() as u64);

    copy_region(
        &mut src_file,
        &mut src_cursor,
        0,
        copy_end,
        &mut out_file,
        buffer,
        cancel,
        &mut |delta| {
            copied = copied.saturating_add(delta);
            on_progress(copied.min(total), total);
        },
    )?;

    write_all_retry(&mut out_file, &xml_bytes)?;
    copied = copied.saturating_add(xml_bytes.len() as u64);

    let mut out_header = info.header.clone();
    out_header.flags &= !WIM_HDR_FLAG_WRITE_IN_PROGRESS;
    out_header.xml_data_reshdr = ResHdr {
        size_in_wim: xml_bytes.len() as u64,
        flags: RESHDR_FLAG_METADATA,
        offset_in_wim: copy_end,
        uncompressed_size: xml_bytes.len() as u64,
    };
    out_header.integrity_table_reshdr = ResHdr::default();

    out_file.flush()?;
    let mut raw_out = out_file.into_inner().map_err(|e| Error::Io(e.into_error()))?;
    raw_out.seek(SeekFrom::Start(0))?;
    write_all_retry(&mut raw_out, &out_header.to_bytes())?;
    raw_out.flush()?;
    on_progress(total, total);
    Ok((copied, patched_count))
}

fn copy_region<F>(
    src: &mut File,
    src_cursor: &mut u64,
    offset: u64,
    len: u64,
    dst: &mut impl Write,
    buffer: &mut [u8],
    cancel: &CancelToken,
    on_delta: &mut F,
) -> Result<()>
where
    F: FnMut(u64),
{
    if *src_cursor != offset {
        src.seek(SeekFrom::Start(offset))?;
        *src_cursor = offset;
    }
    let mut remaining = len;
    while remaining > 0 {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let want = (remaining.min(buffer.len() as u64)) as usize;
        let n = read_exact_retry(src, &mut buffer[..want])?;
        if n == 0 {
            return Err(Error::Wim(
                "unexpected EOF while reading WIM resource data".to_string(),
            ));
        }
        write_all_retry(dst, &buffer[..n])?;
        remaining -= n as u64;
        *src_cursor += n as u64;
        on_delta(n as u64);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("winforgex-test-{label}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn build_synthetic_wim(path: &Path, blobs: &[(u8, Vec<u8>)], xml: &str, version: u32) {
        let mut f = File::create(path).unwrap();
        f.write_all(&[0u8; WIM_HEADER_SIZE as usize]).unwrap();
        let mut cursor = WIM_HEADER_SIZE as u64;
        let mut entries = Vec::new();
        let mut boot_meta = ResHdr::default();

        for (i, (flags, data)) in blobs.iter().enumerate() {
            let reshdr = ResHdr {
                size_in_wim: data.len() as u64,
                flags: *flags,
                offset_in_wim: cursor,
                uncompressed_size: data.len() as u64,
            };
            f.write_all(data).unwrap();
            if *flags & RESHDR_FLAG_METADATA != 0 && boot_meta.is_zero() {
                boot_meta = reshdr;
            }
            let mut sha1 = [0u8; 20];
            sha1[0] = i as u8;
            entries.push(LookupEntry {
                reshdr,
                part_number: 1,
                refcnt: 1,
                sha1,
            });
            cursor += data.len() as u64;
        }

        let table_offset = cursor;
        let mut table_len = 0u64;
        for entry in &entries {
            f.write_all(&entry.to_bytes()).unwrap();
            table_len += LOOKUP_ENTRY_SIZE as u64;
        }
        cursor += table_len;

        let xml_bytes = encode_utf16le_with_bom(xml);
        let xml_offset = cursor;
        f.write_all(&xml_bytes).unwrap();

        let header = WimHeader {
            wim_version: version,
            flags: WIM_HDR_FLAG_READONLY,
            chunk_size: 32768,
            guid: [7u8; 16],
            part_number: 1,
            total_parts: 1,
            image_count: 2,
            blob_table_reshdr: ResHdr {
                size_in_wim: table_len,
                flags: RESHDR_FLAG_METADATA,
                offset_in_wim: table_offset,
                uncompressed_size: table_len,
            },
            xml_data_reshdr: ResHdr {
                size_in_wim: xml_bytes.len() as u64,
                flags: RESHDR_FLAG_METADATA,
                offset_in_wim: xml_offset,
                uncompressed_size: xml_bytes.len() as u64,
            },
            boot_metadata_reshdr: boot_meta,
            boot_idx: 1,
            integrity_table_reshdr: ResHdr::default(),
        };

        f.seek(SeekFrom::Start(0)).unwrap();
        f.write_all(&header.to_bytes()).unwrap();
    }

    #[test]
    fn parses_patches_and_splits_synthetic_wim() {
        let dir = temp_dir("split");
        let src = dir.join("install.wim");
        let out_dir = dir.join("out");
        std::fs::create_dir_all(&out_dir).unwrap();

        let meta_blob = b"METADATA-BYTES-01".to_vec();
        let file_a = vec![b'A'; 400];
        let file_b = vec![b'B'; 500];
        let file_c = vec![b'C'; 450];
        let xml = "<WIM><TOTALBYTES>1367</TOTALBYTES><IMAGE INDEX=\"1\"><NAME>Windows 11 Home</NAME><WINDOWS><INSTALLATIONTYPE>Client</INSTALLATIONTYPE></WINDOWS></IMAGE><IMAGE INDEX=\"2\"><NAME>Windows 11 Pro</NAME><WINDOWS><INSTALLATIONTYPE>Server</INSTALLATIONTYPE></WINDOWS></IMAGE></WIM>";

        build_synthetic_wim(
            &src,
            &[
                (RESHDR_FLAG_METADATA, meta_blob.clone()),
                (0, file_a.clone()),
                (0, file_b.clone()),
                (0, file_c.clone()),
            ],
            xml,
            WIM_VERSION_STANDARD,
        );

        let info = inspect_wim(&src).unwrap();
        assert_eq!(info.images.len(), 2);
        assert_eq!(info.images[0].name.as_deref(), Some("Windows 11 Home"));
        assert_eq!(info.images[0].installation_type.as_deref(), Some("Client"));

        let mut buf = vec![0u8; 256];
        let cancel = CancelToken::new();
        let (parts, patched) =
            split_wim_raw(&src, &out_dir, 600, true, &mut buf, &cancel, |_, _| {}).unwrap();

        assert_eq!(patched, 1);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].file_name().unwrap(), "install.swm");
        assert_eq!(parts[1].file_name().unwrap(), "install2.swm");
        assert_eq!(parts[2].file_name().unwrap(), "install3.swm");

        // Verify part 1 header, XML patching, GUID match, and exact blob contents.
        let mut p1 = File::open(&parts[0]).unwrap();
        let mut hdr1_bytes = [0u8; WIM_HEADER_SIZE as usize];
        p1.read_exact(&mut hdr1_bytes).unwrap();
        let hdr1 = WimHeader::from_bytes(&hdr1_bytes).unwrap();
        assert_eq!(hdr1.part_number, 1);
        assert_eq!(hdr1.total_parts, 3);
        assert_ne!(hdr1.flags & WIM_HDR_FLAG_SPANNED, 0);
        assert!(hdr1.integrity_table_reshdr.is_zero());

        let xml1 = read_xml_utf16le(&mut p1, &hdr1.xml_data_reshdr).unwrap();
        assert!(!xml1.contains("<INSTALLATIONTYPE>Client</INSTALLATIONTYPE>"));
        assert_eq!(xml1.matches("<INSTALLATIONTYPE>Server</INSTALLATIONTYPE>").count(), 2);

        let tbl1 = read_lookup_table(&mut p1, &hdr1.blob_table_reshdr).unwrap();
        assert_eq!(tbl1.len(), 2);
        assert!(tbl1.iter().all(|e| e.part_number == 1));

        // Verify part 2 payload matches file_b byte-for-byte and its table only lists part 2 blobs.
        let mut p2 = File::open(&parts[1]).unwrap();
        let mut hdr2_bytes = [0u8; WIM_HEADER_SIZE as usize];
        p2.read_exact(&mut hdr2_bytes).unwrap();
        let hdr2 = WimHeader::from_bytes(&hdr2_bytes).unwrap();
        assert_eq!(hdr2.part_number, 2);
        assert_eq!(hdr2.total_parts, 3);
        assert_eq!(hdr2.guid, hdr1.guid);
        assert_eq!(hdr2.boot_idx, 0);

        let tbl2 = read_lookup_table(&mut p2, &hdr2.blob_table_reshdr).unwrap();
        assert_eq!(tbl2.len(), 1);
        assert_eq!(tbl2[0].part_number, 2);

        let mut actual_b = vec![0u8; file_b.len()];
        p2.seek(SeekFrom::Start(tbl2[0].reshdr.offset_in_wim)).unwrap();
        p2.read_exact(&mut actual_b).unwrap();
        assert_eq!(actual_b, file_b);

        // Verify part 3 table only lists part 3 blobs.
        let mut p3 = File::open(&parts[2]).unwrap();
        let mut hdr3_bytes = [0u8; WIM_HEADER_SIZE as usize];
        p3.read_exact(&mut hdr3_bytes).unwrap();
        let hdr3 = WimHeader::from_bytes(&hdr3_bytes).unwrap();
        assert_eq!(hdr3.part_number, 3);
        let tbl3 = read_lookup_table(&mut p3, &hdr3.blob_table_reshdr).unwrap();
        assert_eq!(tbl3.len(), 1);
        assert_eq!(tbl3[0].part_number, 3);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_solid_wim_split_with_helpful_hint() {
        let dir = temp_dir("solid");
        let src = dir.join("install.esd");
        build_synthetic_wim(&src, &[(RESHDR_FLAG_SOLID, vec![1u8; 64])], "<WIM/>", WIM_VERSION_SOLID);
        let info = inspect_wim(&src).unwrap();
        let err = plan_split(&info, 1024).unwrap_err();
        assert!(err.to_string().contains("--fs exfat"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn patches_standalone_wim_in_memory() {
        let dir = temp_dir("standalone");
        let src = dir.join("install.wim");
        let dst = dir.join("patched.wim");
        let xml = "<WIM><IMAGE INDEX=\"1\"><WINDOWS><INSTALLATIONTYPE>Client</INSTALLATIONTYPE></WINDOWS></IMAGE></WIM>";
        build_synthetic_wim(&src, &[(0, vec![42u8; 128])], xml, WIM_VERSION_STANDARD);

        let mut buf = vec![0u8; 64];
        let (_, patched) =
            write_patched_wim_raw(&src, &dst, &mut buf, &CancelToken::new(), |_, _| {}).unwrap();
        assert_eq!(patched, 1);

        let out_info = inspect_wim(&dst).unwrap();
        assert_eq!(out_info.images[0].installation_type.as_deref(), Some("Server"));
        assert!(out_info.header.integrity_table_reshdr.is_zero());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
