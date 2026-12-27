#if defined(__APPLE__) && (defined(__aarch64__) || defined(__arm64__))
#    include <algorithm>
#    include <chrono>
#    include <cstdio>
#    include <cstring>
#    include <functional>
#    include <thread>

#    include <dlfcn.h>

#    include "utility/delay.hpp"
#    include "utility/macho.hpp"
#    include "utility/process.hpp"

// do not reorder
#    include <error.hpp>
#    include <patcher/patcher.hpp>

using namespace lol;
using namespace lol::patcher;
using namespace std::chrono_literals;

// Fopen hook payload, allocated in target process. This is too big to fit in any code cave.
struct Payload_fopen_hook {
    unsigned char fopen_hook[0x100] = {};
    PtrStorage fopen_org_ptr = {};       // points to original_fopen below (for double-deref in shellcode)
    char prefix[0x100] = {};
    PtrStorage original_fopen = {};      // actual resolved fopen address
};

__asm__(R"(
.text

.global _fopen_hook_shellcode_beg
.global _fopen_hook_shellcode_end

.set buffer_size, 0x200

filename .req x19
mode .req x20
filename_len .req x21
fopen_org .req x22

.p2align 8
_fopen_hook_shellcode_beg:
    stp     fp, lr, [sp, #-16]!
    mov     fp, sp
    stp     filename, mode, [sp, #-16]!
    stp     filename_len, fopen_org, [sp, #-16]!
    sub     sp, sp, #buffer_size

    mov     filename, x0
    mov     mode, x1

    adr     fopen_org, Lfopen_org_ref    ; fopen_org = (function**)&fopen_org_ref
    ldr     fopen_org, [fopen_org]       ; fopen_org = *fopen_org
    ldr     fopen_org, [fopen_org]       ; fopen_org

Lcheck_args_not_null:
    cbz     filename, Lcall_with_filename
    cbz     mode, Lcall_with_filename

Lcheck_mode_eq_rb:
    ldrb    w2, [mode]
    cmp     w2, #'r'
    b.ne    Lcall_with_filename
    ldrb    w2, [mode, #1]
    cmp     w2, #'b'
    b.ne    Lcall_with_filename
    ldrb    w2, [mode, #2]
    cbnz    w2, Lcall_with_filename


Lget_filename_length:
    mov     filename_len, #0
    mov     x0, filename
    Lget_filename_length_continue:
        ldrb    w2, [x0], #1
        cbz     w2, Lget_filename_length_break
        add     filename_len, filename_len, #1
        cmp     filename_len, 0x80      ; check filename length
        b.ge    Lcall_with_filename
        b       Lget_filename_length_continue
Lget_filename_length_break:

Lcheck_suffix:
    cmp     filename_len, #7         ; strlen(".client") = 7
    b.lt    Lcall_with_filename

    add     x0, filename, filename_len
    sub     x0, x0, #7               ; ptr to last 7 chars + null
    ldr     x2, [x0]                 ; load 8 bytes
    movz    x3, #0x632E, lsl #0      ; ".c"
    movk    x3, #0x696C, lsl #16     ; "li"
    movk    x3, #0x6E65, lsl #32     ; "en"
    movk    x3, #0x0074, lsl #48     ; "t\0"
    cmp     x2, x3
    b.ne    Lcall_with_filename

Lwrite_prefix:
    mov     x0, sp                   ; dst = buffer
    adr     x1, Lprefix              ; src = &prefix
    Lwrite_prefix_continue:
        ldrb    w2, [x1], #1
        strb    w2, [x0], #1
        cbnz    w2, Lwrite_prefix_continue

Lwrite_filename:
    sub     x0, x0, #1               ; dst = buffer[strlen(buffer)]
    mov     x1, filename             ; src = filename
    Lwrite_filename_continue:
        ldrb    w2, [x1], #1
        strb    w2, [x0], #1
        cbnz    w2, Lwrite_filename_continue

Lcall_with_buffer:
    mov     x0, sp                   ; filename = buffer
    mov     x1, mode
    blr     fopen_org
    cbnz    x0, Lreturn

Lcall_with_filename:
    mov     x0, filename
    mov     x1, mode
    blr     fopen_org

Lreturn:
    add     sp, sp, #buffer_size
    ldp     filename_len, fopen_org, [sp], #16
    ldp     filename, mode, [sp], #16
    ldp     fp, lr, [sp], #16
    ret

.p2align 8
_fopen_hook_shellcode_end:
Lfopen_org_ref:
    .quad   0x11223344556677

Lprefix:
    .quad   0x11223344556677
)");
extern "C" {
    extern unsigned char fopen_hook_shellcode_beg[];
    extern unsigned char fopen_hook_shellcode_end[];
}

// A function that always returns true, used to bypass wad_verify.
struct Payload_wad_verify {
    unsigned char return_true[0x8] = {
        // clang-format off
        0x20, 0x00, 0x80, 0xD2, 0xC0, 0x03, 0x5F, 0xD6,
        // clang-format on
    };
    PtrStorage fopen_hook_ptr = {};
};

static PtrStorage find_wad_verify(const uint8_t* text_beg, const uint8_t* text_end, uint64_t text_addr) {
    // C3 24 80 52  MOV  W3, #0x126
    // 04 20 80 52  MOV  W4, #0x100
    // 36 03 00 94  BL   wad_verify   <= we want address of wad_verify
    uint8_t const PATTERN[] = {0xC3, 0x24, 0x80, 0x52, 0x04, 0x20, 0x80, 0x52};

    const auto i = std::search(text_beg, text_end, std::begin(PATTERN), std::end(PATTERN));

    // Not found or found at the very end of the section (need 4 more bytes for BL instruction)
    if ((text_end - i) < (sizeof(PATTERN) + 4)) return 0;

    const uint8_t* text_bl = i + sizeof(PATTERN);
    const uint32_t instr = *(uint32_t const*)text_bl;
    const uint32_t opcode = instr & 0xFC000000;
    if (opcode != 0x94000000 && opcode != 0x14000000) return 0;
    const int32_t offset = (int32_t)(instr << 6) >> 6;
    const uint64_t bl_offset = text_bl - text_beg;
    const uint64_t bl_pc = text_addr + bl_offset;
    return bl_pc + (int64_t)offset * 4;
}

// Runs one patch step, naming it in the log if the kernel rejects it.
template <typename F>
static auto patch_step(char const* what, F&& step) -> void {
    try {
        step();
    } catch (std::exception const& e) {
        patch_log("patch step FAILED [%s]: %s", what, e.what());
        throw;
    }
}

struct Context {
    std::uint64_t off_wad_verify = {};
    std::uint64_t off_fopen_ptr = {};
    PtrStorage ptr_fopen_hook_addr = {};
    std::string prefix;

    auto set_prefix(fs::path const& profile_path) -> void {
        prefix = fs::absolute(profile_path.lexically_normal()).generic_string();
        if (!prefix.ends_with('/')) {
            prefix.push_back('/');
        }
        if (prefix.size() > sizeof(Payload_fopen_hook::prefix) - 1) {
            lol_throw_msg("Prefix path too big!");
        }
    }

    auto scan(Process const& process) -> void {
        auto data = process.Dump();
        auto macho = MachO{};
        macho.parse_data_arm64((MachO::data_t)data.data(), data.size());

        auto const [text_addr, text_data, text_size] = macho.find_section("__text");
        if (!text_data) {
            throw std::runtime_error("Failed to find __text section");
        }
        off_wad_verify = find_wad_verify(text_data, text_data + text_size, text_addr);
        if (!off_wad_verify) {
            throw std::runtime_error("Failed to find wad_verify call");
        }

        if (!(off_fopen_ptr = macho.find_import_ptr("_fopen"))) {
            throw std::runtime_error("Failed to find fopen org");
        }

        patch_log("scan ok: wad_verify=%#llx fopen_slot=%#llx",
                  (unsigned long long)off_wad_verify,
                  (unsigned long long)off_fopen_ptr);
    }

    auto patch(Process const& process, bool patch_wad_verify, bool patch_fopen) -> void {
        auto const ptr_fopen_hook =
            patch_fopen ? process.Allocate<Payload_fopen_hook>() : Ptr<Payload_fopen_hook>{};

        // Write shellcode to newly allocated memory (not code-signed).
        // Each step is logged on failure: without a debugger attached the
        // kernel may refuse to make memory executable in another process, and
        // the log needs to say exactly which call was rejected.
        if (patch_fopen) {
            // Resolve fopen via dlsym. The dyld shared cache is mapped at the
            // same virtual address in every process on the same boot, so this
            // address is valid inside the game process too.
            auto real_fopen = (PtrStorage)dlsym(RTLD_DEFAULT, "fopen");
            if (!real_fopen) {
                throw std::runtime_error("dlsym failed to resolve fopen");
            }

            auto payload_fopen = Payload_fopen_hook{};
            payload_fopen.original_fopen = real_fopen;
            payload_fopen.fopen_org_ptr =
                (PtrStorage)ptr_fopen_hook + offsetof(Payload_fopen_hook, original_fopen);
            memcpy(payload_fopen.fopen_hook, fopen_hook_shellcode_beg, sizeof(Payload_fopen_hook::fopen_hook));
            memcpy(payload_fopen.prefix, prefix.c_str(), prefix.size() + 1);

            ptr_fopen_hook_addr = (PtrStorage)ptr_fopen_hook;
            patch_step("hook: mark writable", [&] { process.MarkWritable(ptr_fopen_hook); });
            patch_step("hook: write payload", [&] { process.Write(ptr_fopen_hook, payload_fopen); });
            patch_step("hook: mark executable", [&] { process.MarkExecutable(ptr_fopen_hook); });
        }

        // Write wad_verify bypass (modifies __TEXT.__text).
        if (patch_wad_verify) {
            auto const ptr_wad_verify = process.Rebase<Payload_wad_verify>(off_wad_verify);
            auto payload_wad_verify = Payload_wad_verify{};
            payload_wad_verify.fopen_hook_ptr = (PtrStorage)ptr_fopen_hook;

            patch_step("wad_verify: mark writable", [&] { process.MarkWritable(ptr_wad_verify); });
            patch_step("wad_verify: write bypass", [&] { process.Write(ptr_wad_verify, payload_wad_verify); });
            patch_step("wad_verify: mark executable", [&] { process.MarkExecutable(ptr_wad_verify); });
        }
    }
};

auto patcher::run(std::function<void(Message, char const*)> update,
                  fs::path const& profile_path,
                  fs::path const& config_path,
                  fs::path const& game_path,
                  fs::names const& opts) -> void {
    if ((fopen_hook_shellcode_end - fopen_hook_shellcode_beg) != sizeof(Payload_fopen_hook::fopen_hook)) {
        throw std::runtime_error("fopen hook miscompiled!");
    }

    auto ctx = Context{};
    ctx.set_prefix(profile_path);
    (void)config_path;
    auto const scan_only = opts == "scan-only";
    auto const wad_only = opts == "wad-verify-only";
    auto const fopen_only = opts == "fopen-only";
    auto const patch_fopen = !wad_only;
    auto const patch_wad_verify = !fopen_only;

    // Refuse to inject when the game was patched after the overlay was built: the
    // overlay's WADs no longer match this build, and serving them makes the
    // client fail the mount, write SOFT_REPAIR, and trigger a repair loop.
    // Checked once here (so a patch that already landed fails immediately) and
    // again per launch (so a patch that lands while we wait for the game does
    // not slip through).
    auto const stamped_build = read_build_stamp(profile_path);
    auto const overlay_stale = [&]() -> bool {
        if (scan_only || stamped_build.empty()) return false;
        auto const current_build = game_build_id(game_path);
        if (current_build.empty() || current_build == stamped_build) return false;
        patch_log("overlay is stale: built for %s, game is %s - refusing to patch",
                  stamped_build.c_str(),
                  current_build.c_str());
        update(M_STALE_OVERLAY, "");
        return true;
    };

    if (overlay_stale()) {
        throw PatcherStaleOverlay(
            "Game was updated since these skins were applied; re-apply your skins.");
    }

    std::uint32_t last_patched_pid = 0;
    for (;;) {
        auto pid = Process::FindPid("/LeagueofLegends");
        if (!pid) {
            last_patched_pid = 0;
            update(M_WAIT_START, "");
            sleep_ms(10);
            continue;
        }

        // Skip if we already patched this exact PID (process still winding down)
        if (pid == last_patched_pid) {
            sleep_ms(100);
            continue;
        }

        // Per-iteration try/catch: a single bad patch attempt (e.g. game process
        // racing through dyld init faster than we can attach, mach_vm_* error on
        // a partially-initialized task, ptrace EBUSY) must not exit the patcher.
        // Mark this PID as last_patched so we don't busy-spin retrying it, log the
        // reason to stderr (visible in Tauri console), and let the next FindPid
        // iteration handle the next game launch.
        try {
            update(M_FOUND, "");
            auto process = Process::Open(pid);

            // Attach can land before dyld has mapped the main image. Wait for a
            // valid task base (same guard as the Intel path) so the Mach-O scan
            // and mach_vm_* calls do not fail on a half-initialized task.
            if (!process.WaitInitialized(5000)) {
                throw std::runtime_error("League process did not initialize");
            }

            update(M_SCAN, "");
            ctx.scan(process);

            if (!scan_only) {
                if (overlay_stale()) {
                    throw PatcherStaleOverlay(
                        "Game was updated since these skins were applied; re-apply your skins.");
                }

                // Check if this process was already patched by a previous patcher
                // instance. Only a wad_verify-only run can be skipped safely: for
                // a full patch we simply re-apply both writes, which is harmless.
                if (patch_wad_verify && !patch_fopen) {
                    auto const ptr_wad_verify = process.Rebase(ctx.off_wad_verify);
                    unsigned char probe[8] = {};
                    Payload_wad_verify expected{};
                    if (process.TryReadMemory((void*)(uintptr_t)ptr_wad_verify, probe, sizeof(probe))
                        && std::memcmp(probe, expected.return_true, sizeof(probe)) == 0) {
                        // Already patched — just wait for this game to exit
                        patch_log("pid=%u already patched, waiting for exit", pid);
                        last_patched_pid = pid;
                        update(M_WAIT_EXIT, "");
                        run_until_or(
                            3h,
                            Intervals{5s, 10s, 15s},
                            [&] { return process.IsExited(); },
                            []() -> bool { throw PatcherTimeout(std::string("Timed out exit")); });
                        update(M_DONE, "");
                        continue;
                    }
                }

                update(M_PATCH, "");

                // Phase 1: Freeze process, write shellcode + wad_verify bypass.
                //
                // Freezing is done with task_suspend rather than ptrace. League
                // denies debugger attachment within milliseconds of launching, and
                // the kernel answers an attach attempt by killing the caller, so
                // ptrace is not usable here at all. task_suspend goes through the
                // task port we already hold and never makes us a debugger.
                process.Suspend();
                {
                    struct ResumeGuard {
                        Process const& process;
                        ~ResumeGuard() noexcept { process.Resume(); }
                    } resume_guard{process};

                    ctx.patch(process, patch_wad_verify, patch_fopen);
                }
                patch_log("patched pid=%u", pid);

                // Phase 2: Point the _fopen import slot at the hook. With chained
                // fixups the slot is resolved at load time; the wait keeps this
                // safe for very early attaches.
                if (patch_fopen) {
                    auto const ptr_fopen_ptr = process.Rebase(ctx.off_fopen_ptr);
                    auto const real_fopen = (PtrStorage)dlsym(RTLD_DEFAULT, "fopen");
                    PtrStorage current = 0;
                    auto wrote_hook = false;

                    for (int i = 0; i < 5000; i++) {
                        if (!process.TryReadMemory((void*)(uintptr_t)ptr_fopen_ptr, &current, sizeof(current))) {
                            break;
                        }
                        if (current == real_fopen) {
                            PtrStorage hook_addr = ctx.ptr_fopen_hook_addr;
                            // With chained fixups the _fopen slot lives in
                            // __DATA_CONST.__got, which dyld marks read-only
                            // (SG_READ_ONLY) once binding is done. mach_vm_write
                            // on it fails with KERN_PROTECTION_FAILURE unless the
                            // page is first made writable with VM_PROT_COPY.
                            patch_step("fopen: mark got writable", [&] {
                                process.MarkMemoryWritable((void*)(uintptr_t)ptr_fopen_ptr, sizeof(hook_addr));
                            });
                            patch_step("fopen: write got hook", [&] {
                                process.WriteMemory((void*)(uintptr_t)ptr_fopen_ptr, &hook_addr, sizeof(hook_addr));
                            });
                            wrote_hook = true;
                            break;
                        }
                        sleep_ms(1);
                    }

                    if (!wrote_hook) {
                        patch_log("fopen hook NOT installed: slot never matched dlsym (current=%#llx expected=%#llx)",
                                  (unsigned long long)current,
                                  (unsigned long long)real_fopen);
                    }
                }
            }

            last_patched_pid = pid;
            update(M_WAIT_EXIT, "");
            run_until_or(
                3h,
                Intervals{5s, 10s, 15s},
                [&] { return process.IsExited(); },
                []() -> bool { throw PatcherTimeout(std::string("Timed out exit")); });

            update(M_DONE, "");
        } catch (PatcherAborted const&) {
            throw;  // user-initiated abort: propagate so mod_runoverlay can clean up
        } catch (PatcherStaleOverlay const&) {
            // The overlay was built for a different game build. Injecting it
            // would make the client fail the WAD mount and trigger a repair, and
            // retrying would only spam the UI. Propagate so runoverlay stops.
            throw;
        } catch (std::exception const& e) {
            last_patched_pid = pid;  // don't hot-spin on the same broken PID
            patch_log("failed for pid=%u: %s", pid, e.what());
            // Fall through to next iteration — patcher stays alive and keeps watching.
        }
    }
}

#endif
