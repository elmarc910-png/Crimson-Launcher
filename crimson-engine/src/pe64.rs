//! PE64 (PE32+) parser for Xbox Scarlett binaries
//! Based on victory-pe patterns from VIctorious-AMD

use anyhow::{Context, Result, bail};
use object::{Object, ObjectSection, BinaryFormat, read::pe::PeFile64};
use object::read::pe::{ImageNtHeaders, ImageOptionalHeader};
use object::LittleEndian as LE;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Pe64 {
    pub file_data: Vec<u8>,
    pub image_base: u64,
    pub entry_point: u64,
    pub sections: Vec<SectionInfo>,
    pub imports: Vec<ImportInfo>,
    pub exports: Vec<ExportInfo>,
    pub tls: Option<TlsInfo>,
    pub relocations: Vec<RelocationInfo>,
    pub stack_reserve: u64,
    pub stack_commit: u64,
    pub heap_reserve: u64,
    pub heap_commit: u64,
    pub size_of_image: u64,
    pub size_of_headers: u32,
    pub characteristics: u16,
    pub dll_characteristics: u16,
    pub is_dll: bool,
    pub original_hash: blake3::Hash,
}

#[derive(Debug, Clone)]
pub struct SectionInfo {
    pub name: String,
    pub virtual_address: u32,
    pub virtual_size: u32,
    pub raw_offset: u32,
    pub raw_size: u32,
    pub characteristics: u32,
}

#[derive(Debug, Clone)]
pub struct ImportInfo {
    pub dll_name: String,
    pub entries: Vec<ImportEntry>,
}

#[derive(Debug, Clone)]
pub struct ImportEntry {
    pub name: Option<String>,
    pub ordinal: Option<u16>,
    pub iat_slot_rva: u32,
    pub hint: u16,
}

#[derive(Debug, Clone)]
pub struct ExportInfo {
    pub name: String,
    pub address: u32,
    pub ordinal: u16,
}

#[derive(Debug, Clone)]
pub struct TlsInfo {
    pub directory_rva: u32,
    pub callbacks_va: u64,
    pub callback_rvas: Vec<u32>,
    pub index: u32,
}

#[derive(Debug, Clone)]
pub struct RelocationInfo {
    pub rva: u32,
    pub type_: u16,
}

impl Pe64 {
    pub fn parse(path: &Path) -> Result<Self> {
        // Validate file exists and has content
        if !path.exists() {
            bail!("File does not exist: {}", path.display());
        }

        let file_data = std::fs::read(path)
            .with_context(|| format!("Reading file: {}", path.display()))?;

        // Check file size > 0
        if file_data.is_empty() {
            bail!("File is empty: {}", path.display());
        }

        // Check MZ signature (DOS header)
        if file_data.len() < 2 || file_data[0] != 0x4D || file_data[1] != 0x5A {
            bail!("Invalid DOS signature (MZ not found): {}", path.display());
        }

        // Check PE signature offset
        if file_data.len() < 0x40 {
            bail!("File too small for PE header: {}", path.display());
        }

        let pe_offset = u32::from_le_bytes([
            file_data[0x3C], file_data[0x3D], file_data[0x3E], file_data[0x3F]
        ]) as usize;

        if file_data.len() < pe_offset + 4 {
            bail!("Invalid PE offset in DOS header: {}", path.display());
        }

        // Check PE signature (PE\0\0)
        if &file_data[pe_offset..pe_offset+4] != b"PE\0\0" {
            bail!("Invalid PE signature (PE\\0\\0 not found at offset {}): {}", pe_offset, path.display());
        }

        // Check machine type (must be AMD64 / 0x8664)
        if file_data.len() >= pe_offset + 4 + 20 {
            let machine = u16::from_le_bytes([
                file_data[pe_offset + 4],
                file_data[pe_offset + 5],
            ]);
            if machine != 0x8664 {
                bail!("Invalid machine type 0x{:04X} (expected AMD64/0x8664): {}", machine, path.display());
            }
        }

        let original_hash = blake3::hash(&file_data);
        let file = object::File::parse(&*file_data)
            .with_context(|| "Parsing PE file")?;

        // Verify it's PE64 (PE32+)
        if !matches!(file.format(), BinaryFormat::Pe) {
            bail!("Not a valid PE32/PE32+ file (format={:?}): {}", file.format(), path.display());
        }

        let is_pe64 = file.is_64();
        if !is_pe64 {
            bail!("Not a PE64 (PE32+) binary - Xbox Scarlett requires 64-bit: {}", path.display());
        }

        // Double-check architecture from object crate
        if !matches!(file.architecture(), object::Architecture::X86_64) {
            bail!("Architecture mismatch (expected X86_64, got {:?}): {}", file.architecture(), path.display());
        }

        // Get PE header info using PeFile64
        let pe_file = PeFile64::parse(&*file_data).context("Parsing PE64 file")?;
        let nt_headers = pe_file.nt_headers();
        let optional_header = nt_headers.optional_header();

        let image_base = optional_header.image_base();
        let entry_point = optional_header.address_of_entry_point() as u64;
        let size_of_image = optional_header.size_of_image() as u64;
        let size_of_headers = optional_header.size_of_headers();
        let stack_reserve = optional_header.size_of_stack_reserve();
        let stack_commit = optional_header.size_of_stack_commit();
        let heap_reserve = optional_header.size_of_heap_reserve();
        let heap_commit = optional_header.size_of_heap_commit();
        let characteristics = nt_headers.file_header().characteristics.get(LE);
        let dll_characteristics = optional_header.dll_characteristics();

        // Check if DLL
        let is_dll = (characteristics & 0x2000) != 0; // IMAGE_FILE_DLL

        // Parse sections
        let mut sections = Vec::new();
        for section in file.sections() {
            let name = section.name().unwrap_or("").to_string();
            let (raw_offset, raw_size) = section.file_range().unwrap_or((0, 0));
            sections.push(SectionInfo {
                name,
                virtual_address: section.address() as u32,
                virtual_size: section.size() as u32,
                raw_offset: raw_offset as u32,
                raw_size: raw_size as u32,
                characteristics: Self::section_kind_to_characteristics(section.kind()),
            });
        }

        // Parse imports
        let mut imports = Vec::new();
        let import_vec = file.imports()?;
        for import in import_vec {
            let mut entries = Vec::new();
            // In object 0.35, library() and name() return &[u8]
            let dll_name = String::from_utf8_lossy(import.library()).to_string();
            let sym_name = String::from_utf8_lossy(import.name()).to_string();

            entries.push(ImportEntry {
                name: Some(sym_name),
                ordinal: None,
                iat_slot_rva: 0,
                hint: 0,
            });
            if !entries.is_empty() {
                imports.push(ImportInfo {
                    dll_name,
                    entries,
                });
            }
        }

        // Parse exports
        let mut exports = Vec::new();
        let exports_list = pe_file.exports()?;
        for (i, export) in exports_list.iter().enumerate() {
            let name_opt = export.name(); // returns &[u8]
            if let Ok(name) = std::str::from_utf8(name_opt) {
                exports.push(ExportInfo {
                    name: name.to_string(),
                    address: export.address() as u32,
                    ordinal: i as u16,
                });
            }
        }

        // Parse TLS
        let tls = Self::parse_tls(&pe_file)?;

        // Parse relocations
        let relocations = Self::parse_relocations(&pe_file, &sections, image_base)?;

        Ok(Pe64 {
            file_data,
            image_base,
            entry_point,
            sections,
            imports,
            exports,
            tls,
            relocations,
            stack_reserve,
            stack_commit,
            heap_reserve,
            heap_commit,
            size_of_image,
            size_of_headers,
            characteristics,
            dll_characteristics,
            is_dll,
            original_hash,
        })
    }

    fn section_kind_to_characteristics(kind: object::SectionKind) -> u32 {
        match kind {
            object::SectionKind::Text => 0x60000020,      // IMAGE_SCN_CNT_CODE | IMAGE_SCN_MEM_EXECUTE | IMAGE_SCN_MEM_READ
            object::SectionKind::Data => 0xC0000040,      // IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ | IMAGE_SCN_MEM_WRITE
            object::SectionKind::ReadOnlyData => 0x40000040, // IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ
            object::SectionKind::UninitializedData => 0x80000080, // IMAGE_SCN_CNT_UNINITIALIZED_DATA | IMAGE_SCN_MEM_READ | IMAGE_SCN_MEM_WRITE
            object::SectionKind::Tls => 0x40000040,       // IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ
            object::SectionKind::Metadata => 0x42000040,  // IMAGE_SCN_LNK_INFO | IMAGE_SCN_MEM_READ
            object::SectionKind::Other => 0x00000000,
            _ => 0x00000000,
        }
    }

    fn parse_tls(pe_file: &PeFile64) -> Result<Option<TlsInfo>> {
        // TLS directory is in the optional header data directories
        // Index 9 = IMAGE_DIRECTORY_ENTRY_TLS
        let data_dirs = pe_file.data_directories();
        if let Some(data_dir) = data_dirs.get(9) {
            let rva = data_dir.virtual_address.get(LE);
            let size = data_dir.size.get(LE);
            if rva != 0 && size != 0 {
                // Need to parse TLS directory from section data
                // For now, return basic info
                return Ok(Some(TlsInfo {
                    directory_rva: rva,
                    callbacks_va: 0,
                    callback_rvas: Vec::new(),
                    index: 0,
                }));
            }
        }
        Ok(None)
    }

    fn parse_relocations(
        pe_file: &PeFile64,
        sections: &[SectionInfo],
        _image_base: u64,
    ) -> Result<Vec<RelocationInfo>> {
        let mut relocations = Vec::new();

        // Base relocation table is directory index 5
        let data_dirs = pe_file.data_directories();
        if let Some(data_dir) = data_dirs.get(5) {
            let rva = data_dir.virtual_address.get(LE);
            let size = data_dir.size.get(LE);
            if rva != 0 && size != 0 {
                // Find section containing relocations
                for section in sections {
                    let start = section.virtual_address as u64;
                    let end = start + section.virtual_size as u64;
                    let rva_u64 = rva as u64;
                    if rva_u64 >= start && rva_u64 < end {
                        let offset = (rva - section.virtual_address) as usize + section.raw_offset as usize;
                        let file_data = pe_file.data();
                        if offset + size as usize <= file_data.len() {
                            let data = &file_data[offset..offset + size as usize];
                            relocations.extend(Self::parse_reloc_block(data, rva)?);
                        }
                        break;
                    }
                }
            }
        }

        Ok(relocations)
    }

    fn parse_reloc_block(data: &[u8], _block_rva: u32) -> Result<Vec<RelocationInfo>> {
        let mut relocations = Vec::new();
        let mut offset = 0;

        while offset + 8 <= data.len() {
            let page_rva = u32::from_le_bytes([data[offset], data[offset+1], data[offset+2], data[offset+3]]);
            let block_size = u32::from_le_bytes([data[offset+4], data[offset+5], data[offset+6], data[offset+7]]);

            if block_size < 8 {
                break;
            }

            let entry_count = (block_size - 8) / 2;
            for i in 0..entry_count as usize {
                let entry_offset = offset + 8 + i * 2;
                if entry_offset + 2 > data.len() {
                    break;
                }
                let entry = u16::from_le_bytes([data[entry_offset], data[entry_offset+1]]);
                let reloc_type = entry >> 12;
                let reloc_offset = entry & 0xFFF;

                if reloc_type != 0 { // Skip ABSOLUTE (type 0)
                    relocations.push(RelocationInfo {
                        rva: page_rva + reloc_offset as u32,
                        type_: reloc_type,
                    });
                }
            }

            offset += block_size as usize;
        }

        Ok(relocations)
    }

    /// Convert RVA to file offset
    pub fn rva_to_file_offset(&self, rva: u32) -> Option<usize> {
        for section in &self.sections {
            let start = section.virtual_address;
            let end = start + section.virtual_size;
            if rva >= start && rva < end {
                let offset = (rva - start) as usize + section.raw_offset as usize;
                return Some(offset);
            }
        }
        None
    }

    /// Get import count
    pub fn import_count(&self) -> usize {
        self.imports.iter().map(|m| m.entries.len()).sum()
    }
}

use blake3;