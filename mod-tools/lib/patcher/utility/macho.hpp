#pragma once
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <unordered_map>
#include <vector>

namespace lol {
    struct MachO {
        using data_t = unsigned char const*;

        struct Header {
            std::uint32_t magic;
            std::uint32_t cputype;
            std::uint32_t cpusubtype;
            std::uint32_t filetype;
            std::uint32_t ncmds;
            std::uint32_t sizeofcmds;
            std::uint32_t flags;
            std::uint32_t reserved;
        };

        struct Command {
            std::uint32_t cmd;
            std::uint32_t cmdsize;
        };

        struct Segment {
            char segname[16];
            std::uint64_t vmaddr;
            std::uint64_t vmsize;
            std::uint64_t fileoff;
            std::uint64_t filesize;
            std::int32_t maxprot;
            std::int32_t initprot;
            std::uint32_t nsects;
            std::uint32_t flags;
        };

        struct Section {
            char sectname[16];
            char segname[16];
            std::uint64_t addr;
            std::uint64_t size;
            std::uint32_t offset;
            std::uint32_t align;
            std::uint32_t reloff;
            std::uint32_t nreloc;
            std::uint32_t flags;
            std::uint32_t reserved1;
            std::uint32_t reserved2;
            std::uint32_t reserved3;
        };

        struct SegSec : Segment {
            std::vector<Section> sections;
        };

        struct DyldInfo {
            std::uint32_t rebase_off;
            std::uint32_t rebase_size;
            std::uint32_t bind_off;
            std::uint32_t bind_size;
            std::uint32_t weak_bind_off;
            std::uint32_t weak_bind_size;
            std::uint32_t lazy_bind_off;
            std::uint32_t lazy_bind_size;
            std::uint32_t export_off;
            std::uint32_t export_size;
        };

        struct Symtab {
            std::uint32_t symoff;
            std::uint32_t nsyms;
            std::uint32_t stroff;
            std::uint32_t strsize;
        };

        struct LinkeditData {
            std::uint32_t dataoff;
            std::uint32_t datasize;
        };

        struct Export {
            struct ReExport {
                std::string name;
                std::uint64_t ordinal;
            };
            struct StubAndResolver {
                std::uint64_t stub_offset;
                std::uint64_t resolver_offset;
            };
            std::optional<std::uint64_t> symbol_offset;
            std::optional<ReExport> reexport;
            std::optional<StubAndResolver> stub_and_resolver;
        };

        struct Symbol {
            std::uint32_t n_strx;
            std::uint8_t n_type;
            std::uint8_t n_sect;
            std::int16_t n_desc;
            std::uint64_t n_value;
        };

        struct BindingLazy {
            std::uint8_t binding_type = 0;
            std::uint8_t sym_flags = 0;
            std::uint8_t segment = 0;
            std::int64_t lib_ord = 0;
            std::uint64_t address = 0;
        };

        void parse_data_amd64(data_t data, size_t size) { parse_data(data, size, 0x1000007); }
        void parse_data_arm64(data_t data, size_t size) { parse_data(data, size, 0x100000C); }
        void parse_data(data_t data, size_t size, std::uint32_t cputype);

        void parse_file_amd64(std::filesystem::path const& filename) { parse_file(filename, 0x1000007); }
        void parse_file_arm64(std::filesystem::path const& filename) { parse_file(filename, 0x100000C); }
        void parse_file(std::filesystem::path const& filename, std::uint32_t cputype);
        std::uint64_t find_export(char const* func_name) const;
        std::uint64_t find_import_ptr(char const* func_name) const;
        std::uint64_t find_stub_refs(std::uint64_t address) const;
        std::tuple<std::uint64_t, MachO::data_t, size_t> find_section(std::string_view name) const;

    private:
        struct Stream;
        void read_impl(data_t data, size_t size);
        void read_stubs(Stream const& org_stream, std::uint64_t address);
        void read_exports(Stream const& org_stream);
        void read_binding_lazy(Stream const& org_stream);
        void read_chained_fixups(std::uint32_t dataoff, std::uint32_t datasize);

        data_t data_ = {};
        size_t size_ = {};
        std::uint32_t cputype_ = {};
        std::vector<SegSec> segments;
        std::unordered_map<std::string, Export> exports;
        std::unordered_map<std::string, BindingLazy> binding_lazy;
        std::unordered_map<std::uint64_t, std::uint64_t> stub_refs;
    };
}

/*************************************************************************************************/
/* Implementation                                                                                */
/*************************************************************************************************/

namespace lol {
    struct MachO::Stream {
        data_t data_ = {};
        size_t size_ = {};

        inline bool empty() { return !size_; }

        template <typename T>
        inline T read_raw() {
            if (size_ < sizeof(T)) {
                throw std::runtime_error("Failed to read raw: no more data!");
            }
            unsigned char raw[sizeof(T)];
            memcpy(raw, data_, sizeof(T));
            T result;
            memcpy(&result, raw, sizeof(T));
            data_ = data_ + sizeof(T);
            size_ -= sizeof(T);
            return result;
        }

        inline uint32_t read_uint32_endian(bool big) {
            auto const raw = read_raw<std::uint32_t>();
            if (!big) return raw;
            return raw >> 24 | ((raw & 0x00FF0000) >> 8) | ((raw & 0x0000FF00) << 8) | (raw << 24);
        }

        inline std::uint64_t read_uleb64() {
            std::uint64_t result = 0;
            for (int shift = 0; true; shift += 7) {
                if (shift + 7 > 63) {
                    throw std::runtime_error("Failed to read uleb64: value too big!");
                }
                auto const c = read_raw<std::uint8_t>();
                result |= ((std::uint64_t)(c & 0x7f) << shift);
                if (!(c & 0x80)) {
                    break;
                }
            }
            return result;
        }

        inline std::int64_t read_sleb64() {
            std::int64_t result = 0;
            for (int shift = 0; true; shift += 7) {
                if (shift + 7 > 63) {
                    throw std::runtime_error("Failed to read uleb64: value too big!");
                }
                auto const c = read_raw<std::uint8_t>();
                result |= ((std::uint64_t)(c & 0x7f) << shift);
                if (!(c & 0x80)) {
                    result <<= 64 - (shift + 7);
                    result >>= 64 - (shift + 7);
                    break;
                }
            }
            return result;
        }

        inline std::string read_zstring() {
            auto result = std::string{};
            while (auto const c = read_raw<char>()) {
                result.push_back(c);
            }
            return result;
        }

        inline Stream copy(std::size_t offset = 0, std::size_t count = (std::size_t)-1) const {
            if (offset > size_) {
                throw std::runtime_error("Failed to seek: out of range!");
            }
            if (auto const remain_data = size_ - offset; count == (std::size_t)-1) {
                count = remain_data;
            } else {
                if (remain_data < count) {
                    throw std::runtime_error("Failed to seek: out of range!");
                }
            }
            return Stream{data_ + offset, count};
        }

        inline void skip(std::size_t count) {
            if (count > size_) {
                throw std::runtime_error("Failed to skip: out of range!");
            }
            data_ += count;
            size_ -= count;
        }
    };

    inline void MachO::parse_data(data_t data, size_t size, std::uint32_t cputype) {
        data_ = data;
        size_ = size;
        cputype_ = cputype;
        segments.clear();
        exports.clear();
        binding_lazy.clear();
        stub_refs.clear();

        auto stream = Stream{data, size};
        auto const magic = stream.read_raw<std::uint32_t>();
        if (magic != 0xBEBAFECA && magic != 0xCAFEBABE) {
            return read_impl(data, size);
        }

        auto const flip_endians = (magic != 0xCAFEBABE);
        auto nfat_arch = stream.read_uint32_endian(flip_endians);
        for (auto i = 0u; i != nfat_arch; ++i) {
            auto const arch_cputype = stream.read_uint32_endian(flip_endians);
            auto const arch_cpusubtype = stream.read_uint32_endian(flip_endians);
            auto const arch_offset = stream.read_uint32_endian(flip_endians);
            auto const arch_size = stream.read_uint32_endian(flip_endians);
            auto const arch_align = stream.read_uint32_endian(flip_endians);

            (void)arch_cpusubtype;  // ignore for now
            (void)arch_align;       // ignore for now
            if (arch_cputype == cputype) {
                if (arch_offset + arch_size > size) {
                    throw std::runtime_error("Invalid Mach-O slice: out of range!");
                }
                return read_impl(data + arch_offset, arch_size);
            }
        }
        throw std::runtime_error("Failed to find Mach-O slice for the specified architecture!");
    }

    inline void MachO::read_impl(data_t data, size_t data_size) {
        this->data_ = data;
        this->size_ = data_size;
        auto const file_stream = Stream{data, data_size};
        auto stream = file_stream.copy();
        auto const header = stream.read_raw<Header>();
        auto chained_fixups_off = std::uint32_t{};
        auto chained_fixups_size = std::uint32_t{};
        auto has_chained_fixups = false;
        for (auto count = header.ncmds; count; --count) {
            auto cmd_stream = stream.copy();
            auto const command = cmd_stream.read_raw<Command>();
            if (command.cmd == 0x80000034) {
                // Modern arm64 binaries (including League) are linked with
                // chained fixups instead of the legacy LC_DYLD_INFO lazy bind
                // table. Without this, _fopen cannot be located at all.
                auto const info = cmd_stream.read_raw<LinkeditData>();
                chained_fixups_off = info.dataoff;
                chained_fixups_size = info.datasize;
                has_chained_fixups = true;
            }
            if (command.cmd == 0x19) {
                auto const segment = cmd_stream.read_raw<Segment>();
                auto& segsec = this->segments.emplace_back(segment);
                for (auto count = segment.nsects; count; --count) {
                    auto const section = cmd_stream.read_raw<Section>();
                    if (std::string_view{section.sectname} == "__stubs") {
                        read_stubs(file_stream.copy(segment.fileoff + section.offset, section.size), section.addr);
                    }
                    segsec.sections.push_back(section);
                }
            }
            if ((command.cmd & ~0x80000000u) == 0x22) {
                auto const info = cmd_stream.read_raw<DyldInfo>();
                read_exports(file_stream.copy(info.export_off, info.export_size));
                read_binding_lazy(file_stream.copy(info.lazy_bind_off, info.lazy_bind_size));
            }
            stream.skip(command.cmdsize);
        }

        if (has_chained_fixups) {
            read_chained_fixups(chained_fixups_off, chained_fixups_size);
        }
    }

    inline void MachO::parse_file(std::filesystem::path const& filename, std::uint32_t cputype) {
        auto result = std::vector<unsigned char>{};
        if (auto file = std::ifstream(filename, std::ios::binary)) {
            auto beg = file.tellg();
            file.seekg(0, std::ios::end);
            auto end = file.tellg();
            file.seekg(std::ios::beg);
            result.resize((std::size_t)(end - beg));
            file.read((char*)result.data(), end - beg);
        }
        parse_data(result.data(), result.size(), cputype);
    }

    inline void MachO::read_stubs(const Stream& org_stream, std::uint64_t address) {
        auto stream = org_stream.copy();
        while (!stream.empty()) {
            if (cputype_ == 0x1000007) {
                auto const opcode = stream.read_raw<std::uint16_t>();
                if (opcode != 0x25FF) {
                    // throw error here
                }
                auto const relative = stream.read_raw<std::int32_t>();
                stub_refs[(address + 6) + relative] = address;
                address += 6;
            } else if (cputype_ == 0x100000C) {
                auto const adrp = stream.read_raw<std::uint32_t>();
                auto const ldr = stream.read_raw<std::uint32_t>();
                auto const br = stream.read_raw<std::uint32_t>();
                if ((adrp & 0x9F000000) != 0x90000000 || (ldr & 0xFF0003FF) != 0xF940021F ||
                    (br & 0xFFFFFC1F) != 0xD61F0000) {
                    // throw error here
                }

                // ADRP: Extract 21-bit signed page offset
                auto const immlo = (adrp & 0x60000000) >> 29;                    // Bits 30:29
                auto const immhi = (adrp & 0x00FFFFE0) >> 5;                     // Bits 23:5
                auto const imm = (immhi << 2) | immlo;                           // Combine into 21-bit value
                auto const sign = (imm & 0x100000) ? 0xFFFFFFFFFFE00000ULL : 0;  // Sign extend from bit 20
                auto const relative = (sign | imm) << 12;                        // Convert page offset to byte offset
                auto const page = (address + relative) & ~0xFFF;

                // LDR: Extract scaled immediate offset
                auto const page_offset = ((ldr >> 10) & 0xFFF) << 3;  // Bits 21:10, scaled by 8
                auto const final_address = page + page_offset;
                stub_refs[final_address] = address;
                address += 12;
            } else {
                throw std::runtime_error("Unsupported CPU type for stubs!");
            }
        }
    }

    inline void MachO::read_exports(Stream const& org_stream) {
        for (auto stack = std::vector<std::pair<std::string, std::size_t>>{{"", 0ull}}; !stack.empty();) {
            auto const [sym_name, offset] = stack.back();
            stack.pop_back();
            auto stream = org_stream.copy(offset);
            if (auto const info_len = stream.read_uleb64()) {
                if (auto const flags = stream.read_uleb64(); flags & 0x08) {
                    auto const ordinal = stream.read_uleb64();
                    auto const name = stream.read_zstring();
                    exports[sym_name] = Export{.reexport = Export::ReExport{
                                                   .name = name,
                                                   .ordinal = ordinal,
                                               }};
                } else if (flags & 0x10) {
                    auto const stub_offset = stream.read_uleb64();
                    auto const resolver_offset = stream.read_uleb64();
                    exports[sym_name] = Export{.stub_and_resolver = Export::StubAndResolver{
                                                   .stub_offset = stub_offset,
                                                   .resolver_offset = resolver_offset,
                                               }};
                } else {
                    auto const symbol_offset = stream.read_uleb64();
                    exports[sym_name] = Export{.symbol_offset = symbol_offset};
                }
            }
            for (auto child_count = (std::uint32_t)stream.read_raw<std::uint8_t>(); child_count; --child_count) {
                auto const child_name = sym_name + stream.read_zstring();
                auto const child_offset = stream.read_uleb64();
                stack.emplace_back(child_name, child_offset);
            }
        }
    }

    inline void MachO::read_binding_lazy(Stream const& org_stream) {
        std::string sym_name = "";
        std::uint8_t binding_type = 0;
        std::uint8_t segment = 0;
        std::uint8_t sym_flags = 0;
        std::int64_t lib_ord = 0;
        std::uint64_t address = 0;
        for (auto stream = org_stream; !stream.empty();) {
            auto const raw_opcode = stream.read_raw<std::uint8_t>();
            auto const opcode = raw_opcode & 0xF0;
            auto const immediate = raw_opcode & 0x0F;
            switch (opcode) {
                case 0x00:
                    sym_name = "";
                    binding_type = 1;
                    segment = 0;
                    sym_flags = 0;
                    lib_ord = 0;
                    address = 0;
                    break;
                case 0x10:
                    lib_ord = immediate;
                    break;
                case 0x20:
                    lib_ord = stream.read_uleb64();
                    break;
                case 0x30:
                    if (immediate) {
                        lib_ord = immediate - std::int64_t{16};
                    } else {
                        lib_ord = 0;
                    }
                    break;
                case 0x40:
                    sym_name = stream.read_zstring();
                    sym_flags = immediate;
                    break;
                case 0x50:
                    binding_type = immediate;
                    break;
                case 0x70:
                    address = stream.read_uleb64();
                    segment = immediate;
                    break;
                case 0x90:
                    binding_lazy[sym_name] = MachO::BindingLazy{
                        .binding_type = binding_type,
                        .sym_flags = sym_flags,
                        .segment = segment,
                        .lib_ord = lib_ord,
                        .address = address,
                    };
                    break;
                default:
                    throw std::runtime_error("Unknown symbol binding opcode");
            }
        }
    }

    // Walks LC_DYLD_CHAINED_FIXUPS and records every bound import pointer as a
    // lazy binding entry. On arm64, dyld resolves imports at load time through
    // chained pointers in __DATA_CONST.__got instead of the legacy lazy bind
    // stream read by read_binding_lazy(), so find_import_ptr() would otherwise
    // always return 0 and the patcher would abort with "Failed to find fopen
    // org" on Apple Silicon.
    inline void MachO::read_chained_fixups(std::uint32_t dataoff, std::uint32_t datasize) {
        if (!data_) return;
        if (std::size_t{dataoff} > size_ || std::size_t{dataoff} + datasize > size_) {
            throw std::runtime_error("Chained fixups: out of range!");
        }
        auto const base = data_ + dataoff;

        auto const read_u16 = [&](std::size_t off) -> std::uint16_t {
            if (off + 2 > datasize) throw std::runtime_error("Chained fixups: truncated!");
            std::uint16_t value = {};
            std::memcpy(&value, base + off, sizeof(value));
            return value;
        };
        auto const read_u32 = [&](std::size_t off) -> std::uint32_t {
            if (off + 4 > datasize) throw std::runtime_error("Chained fixups: truncated!");
            std::uint32_t value = {};
            std::memcpy(&value, base + off, sizeof(value));
            return value;
        };
        auto const read_u64 = [&](std::size_t off) -> std::uint64_t {
            if (off + 8 > datasize) throw std::runtime_error("Chained fixups: truncated!");
            std::uint64_t value = {};
            std::memcpy(&value, base + off, sizeof(value));
            return value;
        };

        auto const version = read_u32(0);
        auto const starts_offset = read_u32(4);
        auto const imports_offset = read_u32(8);
        auto const symbols_offset = read_u32(12);
        auto const imports_count = read_u32(16);
        auto const imports_format = read_u32(20);
        auto const symbols_format = read_u32(24);

        if (version != 0) {
            throw std::runtime_error("Chained fixups: unsupported version!");
        }
        if (symbols_format != 0) {
            // 1 means zlib-compressed symbol strings. Not used by League; rather
            // than silently mis-parse, fail loudly.
            throw std::runtime_error("Chained fixups: compressed symbols unsupported!");
        }
        if (imports_format < 1 || imports_format > 3) {
            throw std::runtime_error("Chained fixups: unsupported imports format!");
        }

        auto const import_stride = imports_format == 1 ? std::size_t{4} : std::size_t{8};
        auto imports = std::vector<std::string>{};
        imports.reserve(imports_count);
        for (std::uint32_t i = 0; i != imports_count; ++i) {
            auto const off = std::size_t{imports_offset} + std::size_t{i} * import_stride;
            auto const raw = imports_format == 3 ? read_u64(off) : read_u32(off);
            auto const name_offset = imports_format == 3 ? std::uint32_t(raw >> 32) : std::uint32_t(raw >> 9);
            auto const name_off = std::size_t{symbols_offset} + name_offset;
            if (name_off >= datasize) {
                throw std::runtime_error("Chained fixups: import name out of range!");
            }
            auto const name_begin = base + name_off;
            auto const remaining = datasize - name_off;
            auto const name_end = (unsigned char const*)std::memchr(name_begin, 0, remaining);
            if (!name_end) {
                throw std::runtime_error("Chained fixups: unterminated import name!");
            }
            imports.emplace_back((char const*)name_begin, (char const*)name_end);
        }

        auto const seg_count = read_u32(starts_offset);
        auto const seg_offsets_off = std::size_t{starts_offset} + 4;
        if (!seg_count) return;

        // The preferred image base is the vmaddr of the first segment with a
        // file mapping (__TEXT); __PAGEZERO has no file contents.
        auto image_base = std::uint64_t{};
        for (auto const& segment : segments) {
            if (segment.filesize != 0) {
                image_base = segment.vmaddr;
                break;
            }
        }

        auto const segment_for_vm = [&](std::uint64_t vm) -> SegSec const* {
            for (auto const& segment : segments) {
                if (segment.filesize == 0) continue;
                if (vm >= segment.vmaddr && vm < segment.vmaddr + segment.vmsize) {
                    return &segment;
                }
            }
            return nullptr;
        };

        for (std::uint32_t si = 0; si != seg_count; ++si) {
            auto const seg_info_offset = read_u32(seg_offsets_off + std::size_t{si} * 4);
            if (!seg_info_offset) continue;

            auto const info_off = std::size_t{starts_offset} + seg_info_offset;
            auto const page_size = read_u16(info_off + 4);
            auto const pointer_format = read_u16(info_off + 6);
            auto const segment_offset = read_u64(info_off + 8);
            auto const page_count = read_u16(info_off + 20);
            auto const page_starts_off = info_off + 22;
            if (!page_size || !page_count) continue;

            auto stride = std::uint64_t{4};
            auto bind_bit = 63;
            auto next_bits = 12;
            auto ordinal_bits = 24;
            switch (pointer_format) {
                case 1:  // DYLD_CHAINED_PTR_ARM64E
                case 9:  // DYLD_CHAINED_PTR_ARM64E_USERLAND
                    stride = 8;
                    bind_bit = 62;
                    next_bits = 11;
                    ordinal_bits = 16;
                    break;
                case 7:  // DYLD_CHAINED_PTR_ARM64E_KERNEL
                    stride = 4;
                    bind_bit = 62;
                    next_bits = 11;
                    ordinal_bits = 16;
                    break;
                case 12:  // DYLD_CHAINED_PTR_ARM64E_USERLAND24
                    stride = 8;
                    bind_bit = 62;
                    next_bits = 11;
                    ordinal_bits = 24;
                    break;
                case 2:   // DYLD_CHAINED_PTR_64
                case 6:   // DYLD_CHAINED_PTR_64_OFFSET
                    stride = 4;
                    bind_bit = 63;
                    next_bits = 12;
                    ordinal_bits = 24;
                    break;
                default:
                    // Unknown format: skip the segment rather than mis-walk it.
                    continue;
            }

            auto const seg_vm = image_base + segment_offset;
            auto const next_mask = (std::uint64_t{1} << next_bits) - 1;
            auto const ordinal_mask = (std::uint64_t{1} << ordinal_bits) - 1;

            for (std::uint32_t page = 0; page != page_count; ++page) {
                auto const page_start = read_u16(page_starts_off + std::size_t{page} * 2);
                if (page_start == 0xFFFF) continue;

                auto page_offsets = std::vector<std::uint16_t>{};
                if (page_start & 0x8000) {
                    // Multiple chain starts on this page: page_start is an index
                    // into the chain_starts array that follows page_start[].
                    auto const chain_array_off = page_starts_off + std::size_t{page_count} * 2;
                    auto const first = std::size_t(page_start & 0x7FFFu);
                    for (auto k = std::size_t{first};; ++k) {
                        auto const value = read_u16(chain_array_off + k * 2);
                        page_offsets.push_back(value & 0x7FFF);
                        if (value & 0x8000) break;
                    }
                } else {
                    page_offsets.push_back(page_start);
                }

                for (auto const offset_in_page : page_offsets) {
                    auto vm = seg_vm + std::uint64_t{page} * page_size + offset_in_page;
                    for (;;) {
                        auto const segment = segment_for_vm(vm);
                        if (!segment) break;

                        auto const file_off =
                            std::size_t{segment->fileoff} + std::size_t{vm - segment->vmaddr};
                        if (file_off + 8 > size_) break;

                        std::uint64_t pointer = {};
                        std::memcpy(&pointer, data_ + file_off, sizeof(pointer));
                        auto const is_bind = (pointer >> bind_bit) & 1;
                        auto const next = (pointer >> 51) & next_mask;

                        if (is_bind) {
                            auto const ordinal = std::uint32_t(pointer & ordinal_mask);
                            if (ordinal < imports.size() && !imports[ordinal].empty()) {
                                binding_lazy[imports[ordinal]] = MachO::BindingLazy{
                                    .binding_type = 1,
                                    .sym_flags = 0,
                                    .segment = std::uint8_t(segment - segments.data()),
                                    .lib_ord = 0,
                                    .address = vm - segment->vmaddr,
                                };
                            }
                        }

                        if (!next) break;
                        vm += next * stride;
                    }
                }
            }
        }
    }

    inline std::uint64_t MachO::find_export(char const* func_name) const {
        if (auto i = exports.find(func_name); i != exports.end()) {
            if (i->second.symbol_offset) {
                return segments.at(0).vmsize + *i->second.symbol_offset;
            }
        }
        return {};
    }

    inline std::uint64_t MachO::find_import_ptr(char const* func_name) const {
        if (auto i = binding_lazy.find(func_name); i != binding_lazy.end()) {
            if (i->second.binding_type == 1) {
                return segments.at(i->second.segment).vmaddr + i->second.address;
            }
        }
        return {};
    }

    inline std::uint64_t MachO::find_stub_refs(std::uint64_t address) const {
        if (auto i = stub_refs.find(address); i != stub_refs.end()) {
            return i->second;
        }
        return {};
    }

    inline std::tuple<std::uint64_t, MachO::data_t, size_t> MachO::find_section(std::string_view name) const {
        auto stream = Stream{data_, size_};
        for (const auto& segment : this->segments) {
            for (const auto& section : segment.sections) {
                if (std::string_view{section.sectname} != name) {
                    continue;
                }
                const auto [data, size] = stream.copy(segment.fileoff + section.offset, section.size);
                return {section.addr, data, size};
            }
        }
        return {};
    }
}
