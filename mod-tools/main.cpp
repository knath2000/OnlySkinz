#include <csignal>
#include <cstdio>
#include <error.hpp>
#include <fs.hpp>
#include <hash/dict.hpp>
#include <io/file.hpp>
#include <log.hpp>
#include <patcher/patcher.hpp>
#include <utility/cli.hpp>
#include <utility/zip.hpp>
#include <wad/archive.hpp>
#include <wad/index.hpp>
#include <algorithm>
#include <cctype>
#include <chrono>
#include <fstream>
#include <thread>
#include <vector>
#include <unistd.h>
#include <unordered_set>

using namespace lol;

static auto FILTER_NONE(wad::Index::Map::const_reference i) noexcept -> bool { return false; }

static auto FILTER_TFT(wad::Index::Map::const_reference i) noexcept -> bool {
    static constexpr std::string_view BLOCKLIST[] = {"map21", "map22"};
    for (auto const& name : BLOCKLIST)
        if (name == i.first) return true;
    return false;
}

static auto is_wad(fs::path const& path) -> bool {
    auto filename = path.filename().generic_string();
    if (filename.ends_with(".wad") || filename.ends_with(".wad.client")) return true;
    if (fs::exists(path / "data")) return true;
    if (fs::exists(path / "data2")) return true;
    if (fs::exists(path / "levels")) return true;
    if (fs::exists(path / "assets")) return true;
    if (fs::exists(path / "assets")) return true;
    if (fs::exists(path / "OBSIDIAN_PACKED_MAPPING.txt")) return true;
    return false;
}

static auto is_rebased_mod(fs::path const& path) -> bool {
    std::ifstream info(path / "META" / "info.json");
    std::string contents{std::istreambuf_iterator<char>{info}, {}};
    return contents.find("\"OnlySkinzRebased\": true") != std::string::npos;
}

static auto mod_addwad(fs::path src, fs::path dst, fs::path game, bool noTFT, bool removeUNK) -> void {
    lol_trace_func(lol_trace_var("{}", src), lol_trace_var("{}", dst), lol_trace_var("{}", game));
    lol_throw_if(src.empty());
    lol_throw_if(dst.empty());
    lol_throw_if(!fs::exists(dst / "META" / "info.json"));

    auto mounted = wad::Mounted{src.filename()};
    if (fs::is_directory(src)) {
        mounted.archive = wad::Archive::pack_from_directory(src);
    } else {
        mounted.archive = wad::Archive::read_from_file(src);
    }

    if (!game.empty()) {
        logi("Indexing game wads");
        auto game_index = wad::Index::from_game_folder(game);
        lol_throw_if_msg(game_index.mounts.empty(), "Not a valid Game folder");
        game_index.remove_filter(noTFT ? FILTER_TFT : FILTER_NONE);

        logi("Rebasing");
        auto base = game_index.find_by_mount_name_or_overlap(mounted.name(), mounted.archive);
        lol_throw_if_msg(!base, "Failed to find base wad for: {}", mounted.name());
        if (removeUNK) {
            mounted.remove_unknown(*base);
        }
        mounted.remove_unmodified(*base);
        mounted.relpath = mounted.relpath.parent_path() / base->relpath.filename();
    } else {
        logw("No game folder selected, falling back to manual rename!");
        auto filename = mounted.relpath.filename().generic_string();
        if (!filename.ends_with(".wad.client")) {
            if (filename.ends_with(".wad")) {
                filename.append(".client");
            } else {
                filename.append(".wad.client");
            }
        }
    }

    mounted.archive.write_to_file(dst / "WAD" / mounted.relpath);
}

static auto mod_copy(fs::path src, fs::path dst, fs::path game, bool noTFT) -> void {
    lol_trace_func(lol_trace_var("{}", src), lol_trace_var("{}", dst), lol_trace_var("{}", game));
    lol_throw_if(src.empty());
    lol_throw_if(dst.empty());
    lol_throw_if(!fs::exists(src / "META" / "info.json"));

    if (src == dst) {
        logi("Creating tmp directory");
        auto tmp = fs::tmp_dir{dst.generic_string() + ".tmp"};
        mod_copy(src, tmp.path, game, noTFT);

        logi("Removing original directory");
        fs::remove_all(src);

        logi("Moving tmp directory");
        tmp.move(src);
        return;
    }

    logi("Indexing mod wads");
    auto mod_index = wad::Index::from_mod_folder(src);

    if (!game.empty()) {
        logi("Indexing game wads");
        auto game_index = wad::Index::from_game_folder(game);
        lol_throw_if_msg(game_index.mounts.empty(), "Not a valid Game folder");
        game_index.remove_filter(noTFT ? FILTER_TFT : FILTER_NONE);

        logi("Rebasing wads");
        mod_index = mod_index.rebase_from_game(game_index);
    }

    logi("Resolving conflicts");
    mod_index.resolve_conflicts(mod_index, false);

    if (fs::exists(dst)) {
        fs::remove_all(dst);
    }

    logi("Copying META files");
    fs::create_directories(dst / "META");
    for (auto const& dirent : fs::directory_iterator(src / "META")) {
        auto relpath = fs::relative(dirent.path(), src);
        fs::copy_file(src / relpath, dst / relpath, fs::copy_options::overwrite_existing);
    }

    logi("Writing wads");
    fs::create_directories(dst);
    mod_index.write_to_directory(dst);
}

static auto mod_export(fs::path src, fs::path dst, fs::path game, bool noTFT) -> void {
    lol_trace_func(lol_trace_var("{}", src), lol_trace_var("{}", dst), lol_trace_var("{}", game));
    lol_throw_if(src.empty());
    lol_throw_if(dst.empty());
    lol_throw_if(!fs::exists(src / "META" / "info.json"));

    logi("Creating tmp directory");
    auto tmp = fs::tmp_dir{dst.generic_string() + ".tmp"};

    logi("Optimizing before zipping");
    mod_copy(src, tmp.path, game, noTFT);

    logi("Zipping mod");
    utility::zip(tmp.path, dst);
}

static auto mod_import(fs::path src, fs::path dst, fs::path game, bool noTFT) -> void {
    lol_trace_func(lol_trace_var("{}", src), lol_trace_var("{}", dst), lol_trace_var("{}", game));
    lol_throw_if(src.empty());
    lol_throw_if(dst.empty());

    logi("Creating tmp directory");
    auto tmp = fs::tmp_dir{dst.generic_string() + ".tmp"};

    if (is_wad(src)) {
        auto info_json = fmt::format(
            R"({{ "Author": "Unknown", "Description": "Imported from wad", "Name": "{}", "Version": "1.0.0" }})",
            wad::Mounted::make_name(src));
        auto info = io::File::create(tmp.path / "META" / "info.json");
        info.write(0, info_json.data(), info_json.size());
        mod_addwad(src, tmp.path, game, noTFT, false);
    } else if (auto filename = src.filename().generic_string();
               filename.ends_with(".zip") || filename.ends_with(".fantome")) {
        logi("Unzipping mod");
        utility::unzip(src, tmp.path);

        logi("Optimizing after unzipping");
        mod_copy(tmp.path, tmp.path, is_rebased_mod(tmp.path) ? fs::path{} : game, noTFT);
    } else if (fs::exists(src / "META" / "info.json")) {
        mod_copy(src, tmp.path, game, noTFT);
    } else {
        lol_throw_msg("Unsuported mod file!");
    }

    if (fs::exists(dst)) {
        logi("Remove existing mod");
        fs::remove_all(dst);
    }

    logi("Moving tmp directory");
    tmp.move(dst);
}

namespace {

auto ascii_lower(std::string_view value) -> std::string {
    auto result = std::string{value};
    for (auto& c : result) {
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    }
    return result;
}

auto replace_all_ci(std::string value, std::string_view from, std::string_view to) -> std::string {
    if (from.empty()) return value;
    auto it = value.begin();
    while (it != value.end()) {
        auto match = std::search(it, value.end(), from.begin(), from.end(), [](char lhs, char rhs) {
            return std::tolower(static_cast<unsigned char>(lhs)) ==
                   std::tolower(static_cast<unsigned char>(rhs));
        });
        if (match == value.end()) break;
        auto const pos = static_cast<std::size_t>(match - value.begin());
        value.replace(pos, from.size(), to);
        it = value.begin() + static_cast<std::ptrdiff_t>(pos + to.size());
    }
    return value;
}

auto skins_token(std::string_view path) -> std::string_view {
    static constexpr auto marker = std::string_view{"/Skins/"};
    auto const pos = path.find(marker);
    if (pos == std::string_view::npos) return {};
    auto const start = pos + marker.size();
    auto const end = path.find('/', start);
    return path.substr(start, end == std::string_view::npos ? std::string_view::npos : end - start);
}

// Replace the `<token>` in both the `/Skins/<token>/` directory and the
// `<Champion>_<token>_` filename component. Metadata from older patches can
// name a bank that no longer exists (e.g. `DrMundo_Base2_SFX_audio.bnk`); the
// caller tries these variants until it finds the real entry.
auto replace_skins_token(std::string path, std::string_view token, std::string_view replacement) -> std::string {
    if (token.empty() || token == replacement) return path;
    auto const dir_from = std::string{"/Skins/"} + std::string{token} + "/";
    auto const dir_to = std::string{"/Skins/"} + std::string{replacement} + "/";
    path = replace_all_ci(std::move(path), dir_from, dir_to);
    auto const file_from = std::string{"_"} + std::string{token} + "_";
    auto const file_to = std::string{"_"} + std::string{replacement} + "_";
    path = replace_all_ci(std::move(path), file_from, file_to);
    auto const end_from = std::string{"_"} + std::string{token} + ".";
    auto const end_to = std::string{"_"} + std::string{replacement} + ".";
    return replace_all_ci(std::move(path), end_from, end_to);
}

auto base_token_variants(std::string_view token) -> std::vector<std::string> {
    auto variants = std::vector<std::string>{};
    auto add = [&](std::string value) {
        if (value.empty() || value == token) return;
        if (std::find(variants.begin(), variants.end(), value) == variants.end()) {
            variants.push_back(std::move(value));
        }
    };

    auto const lower = ascii_lower(token);
    // League names the default skin "Base". Some packs still carry a stale
    // "Base2"/"Base3" suffix from an older patch, so try the stripped name
    // first and then the neighbouring base names.
    if (lower.starts_with("base")) {
        auto stem = std::string{token};
        while (!stem.empty() && std::isdigit(static_cast<unsigned char>(stem.back()))) {
            stem.pop_back();
        }
        add(stem);
    }
    add("Base");
    add("Base2");
    add("Base3");
    return variants;
}

} // namespace

// Rose-format skins ship META/rose_sounds.json describing audio banks that must
// be aliased inside the WAD ("copy this real-skin bank onto the base skin's
// bank"). Without it a mod that replaces e.g. Briar_Base_SFX_events.bnk points
// at sound ids that are not present in the untouched base audio bank, so those
// events (auto-attacks) come out silent or barely audible. The Rust side parses
// the JSON and writes tab-separated `wad\tfrom\tto` lines.
static auto apply_rose_sounds(wad::Index& overlay, wad::Index const& game, fs::path const& list_file) -> std::unordered_set<hash::Xxh64> {
    auto destinations = std::unordered_set<hash::Xxh64>{};
    if (list_file.empty() || !fs::exists(list_file)) return destinations;
    auto file = std::ifstream(list_file);
    if (!file) {
        logw("Could not open rose_sounds list {}", list_file);
        return destinations;
    }
    // A source can come from the game install (a real skin's banks) or be
    // supplied by the mod itself, and a destination can live in a second WAD
    // (localized voice banks are in `<Champion>.<locale>.wad.client`). The
    // overlay already holds base + mod entries, so search it first, then the
    // raw game index for WADs the overlay has not pulled in yet.
    auto const find_mount_by_entry = [&](hash::Xxh64 hash) -> wad::Mounted const* {
        for (auto const& [name, mounted] : overlay.mounts) {
            if (mounted.archive.entries.contains(hash)) return &mounted;
        }
        for (auto const& [name, mounted] : game.mounts) {
            if (mounted.archive.entries.contains(hash)) return &mounted;
        }
        return nullptr;
    };

    auto applied = std::size_t{};
    auto line = std::string{};
    while (std::getline(file, line)) {
        while (!line.empty() && (line.back() == '\r' || line.back() == '\n')) line.pop_back();
        auto const tab1 = line.find('\t');
        if (tab1 == std::string::npos) continue;
        auto const tab2 = line.find('\t', tab1 + 1);
        if (tab2 == std::string::npos) continue;
        auto const from_path = std::string{line.substr(tab1 + 1, tab2 - tab1 - 1)};
        auto const to_path = std::string{line.substr(tab2 + 1)};
        if (from_path.empty() || to_path.empty()) continue;

        auto const from_hash = hash::Xxh64::from_path(std::string_view{from_path});
        auto const* from_mount = find_mount_by_entry(from_hash);
        if (!from_mount) {
            logw("rose_sounds: source {} not found in game or mod wads", from_path);
            continue;
        }
        auto const from_entry = from_mount->archive.entries.find(from_hash);
        if (from_entry == from_mount->archive.entries.end()) {
            logw("rose_sounds: source {} has no entry in {}", from_path, from_mount->name());
            continue;
        }

        // Prefer the exact destination the pack names. If that bank was renamed
        // or removed by a later patch, try the base-name variants and the same
        // asset derived from the source path before giving up. This is what
        // repairs older packs whose metadata still says e.g. `Base2`.
        auto const from_token = skins_token(from_path);
        auto const to_token = skins_token(to_path);
        auto candidates = std::vector<std::string>{to_path};
        auto add_candidate = [&](std::string candidate) {
            if (candidate.empty()) return;
            if (std::find(candidates.begin(), candidates.end(), candidate) == candidates.end()) {
                candidates.push_back(std::move(candidate));
            }
        };
        for (auto const& variant : base_token_variants(to_token)) {
            add_candidate(replace_skins_token(to_path, to_token, variant));
        }
        for (auto const& variant : base_token_variants(from_token)) {
            add_candidate(replace_skins_token(from_path, from_token, variant));
        }

        wad::Mounted const* to_mount = nullptr;
        auto resolved_to = std::string{};
        auto to_hash = hash::Xxh64{};
        for (auto const& candidate : candidates) {
            auto const candidate_hash = hash::Xxh64::from_path(std::string_view{candidate});
            if (auto const* mount = find_mount_by_entry(candidate_hash)) {
                to_mount = mount;
                resolved_to = candidate;
                to_hash = candidate_hash;
                break;
            }
        }
        if (!to_mount) {
            logw("rose_sounds: destination {} not found in game or mod wads", to_path);
            continue;
        }
        if (from_hash == to_hash) {
            logw("rose_sounds: ignoring self-copy {}", to_path);
            continue;
        }

        // The target WAD (champion or locale) must be present in the overlay as
        // a full replacement; add it if this is the first alias into it.
        auto const overlay_name = to_mount->name();
        auto overlay_mount = overlay.mounts.find(overlay_name);
        if (overlay_mount == overlay.mounts.end()) {
            overlay_mount = overlay.mounts.emplace(overlay_name, *to_mount).first;
        }
        overlay_mount->second.archive.entries.insert_or_assign(to_hash, from_entry->second);
        destinations.insert(to_hash);
        if (resolved_to != to_path) {
            logi("rose_sounds: {} -> {} (resolved to {}) in {}", from_path, to_path, resolved_to, overlay_name);
        } else {
            logi("rose_sounds: {} -> {} in {}", from_path, to_path, overlay_name);
        }
        ++applied;
    }
    if (applied) logi("rose_sounds: applied {} copies", applied);
    return destinations;
}

// A mod can replace a base audio *event* bank without shipping (or aliasing)
// the matching *audio* bank. The event bank then references sound ids that the
// untouched base audio bank does not have, and those events go silent. When we
// cannot prove that custom audio is available, put the game's base event bank
// and its audio entries back so the skin falls back to base auto-attacks,
// abilities, and voice lines instead of going quiet.
static auto restore_base_event_banks(
    wad::Index& overlay,
    wad::Index const& game,
    std::vector<wad::Index> const& mods,
    std::unordered_set<hash::Xxh64> const& rose_destinations) -> void {
    // A mod can put a localized entry (VO) in its champion WAD; mkoverlay
    // moves that overlap into the `.locale` mount. Check every mod archive
    // rather than only the mount that happens to be named after the champion.
    auto const mod_has = [&](hash::Xxh64 hash) {
        for (auto const& mod : mods) {
            for (auto const& mod_mount : mod.mounts) {
                if (mod_mount.second.archive.entries.contains(hash)) return true;
            }
        }
        return false;
    };

    auto restored = std::size_t{};
    for (auto& [mount_name, overlay_mounted] : overlay.mounts) {
        auto const* base_mount = game.find_by_mount_name(mount_name);
        if (!base_mount) continue;
        if (base_mount->relpath.generic_string().find("/Champions/") == std::string::npos) continue;

        auto const dot = mount_name.find('.');
        auto const champ = dot == std::string::npos ? mount_name : mount_name.substr(0, dot);
        auto const locale = dot == std::string::npos ? std::string{} : mount_name.substr(dot + 1);

        auto const prefixes = locale.empty()
            ? std::vector<std::string>{"SFX", "MUS", "AMB"}
            : std::vector<std::string>{"VO"};
        for (auto const& token : std::vector<std::string>{"Base", "Base2", "Base3"}) {
            for (auto const& prefix : prefixes) {
                auto const event_path = locale.empty()
                    ? fmt::format("ASSETS/Sounds/Wwise2016/SFX/Characters/{}/Skins/{}/{}_{}_{}_events.bnk",
                                  champ, token, champ, token, prefix)
                    : fmt::format("ASSETS/Sounds/Wwise2016/VO/{}/Characters/{}/Skins/{}/{}_{}_VO_events.bnk",
                                  locale, champ, token, champ, token);
                auto const event_hash = hash::Xxh64::from_path(std::string_view{event_path});
                if (!mod_has(event_hash)) continue;

                auto const audio_bnk_path = replace_all_ci(event_path, "_events.bnk", "_audio.bnk");
                auto const audio_wpk_path = replace_all_ci(event_path, "_events.bnk", "_audio.wpk");
                auto const audio_bnk_hash = hash::Xxh64::from_path(std::string_view{audio_bnk_path});
                auto const audio_wpk_hash = hash::Xxh64::from_path(std::string_view{audio_wpk_path});

                auto const provided = [&](hash::Xxh64 hash) {
                    return mod_has(hash) || rose_destinations.contains(hash);
                };
                auto const game_has_wpk = base_mount->archive.entries.contains(audio_wpk_hash);
                if (provided(audio_bnk_hash) && (!game_has_wpk || provided(audio_wpk_hash))) {
                    continue;
                }

                auto const game_event = base_mount->archive.entries.find(event_hash);
                if (game_event == base_mount->archive.entries.end()) {
                    logw("rose_sounds: {} overrides a base event bank missing from the game; leaving it", event_path);
                    continue;
                }

                // No usable custom audio: put the game's base event bank and
                // its matching audio entries back so the skin uses base sounds
                // instead of going silent.
                overlay_mounted.archive.entries.insert_or_assign(event_hash, game_event->second);
                auto const restore_if_present = [&](hash::Xxh64 hash) {
                    auto const entry = base_mount->archive.entries.find(hash);
                    if (entry != base_mount->archive.entries.end()) {
                        overlay_mounted.archive.entries.insert_or_assign(hash, entry->second);
                    }
                };
                restore_if_present(audio_bnk_hash);
                if (game_has_wpk) restore_if_present(audio_wpk_hash);
                logw("rose_sounds: no audio bank for {}; using base event/audio banks for {}", event_path, mount_name);
                ++restored;
            }
        }
    }
    if (restored) logi("rose_sounds: restored {} base event bank(s)", restored);
}

static auto mod_mkoverlay(fs::path src, fs::path dst, fs::path game, fs::names mods, bool noTFT, bool ignoreConflict, fs::path rose_list)
    -> void {
    lol_trace_func(lol_trace_var("{}", src), lol_trace_var("{}", dst), lol_trace_var("{}", game));
    lol_throw_if(src.empty());
    lol_throw_if(dst.empty());
    lol_throw_if(game.empty());

    logi("Indexing game");
    auto game_index = wad::Index::from_game_folder(game);
    lol_throw_if_msg(game_index.mounts.empty(), "Not a valid Game folder");
    game_index.remove_filter(noTFT ? FILTER_TFT : FILTER_NONE);

    auto blocked = std::unordered_set<hash::Xxh64>{};
    for (auto const& [_, mounted] : game_index.mounts) {
        auto subchunk_name = fs::path(mounted.relpath).replace_extension(".SubChunkTOC").generic_string();
        blocked.insert(hash::Xxh64(subchunk_name));
    }
    auto mod_queue = std::vector<wad::Index>{};

    logi("Reading mods");
    for (auto const& mod_name : mods) {
        auto mod_index = wad::Index::from_mod_folder(src / mod_name);
        for (auto& [path_, mounted] : mod_index.mounts) {
            std::erase_if(mounted.archive.entries, [&](auto const& kvp) { return blocked.contains(kvp.first); });
        }
        if (mod_index.mounts.empty()) {
            logw("Empty mod: {}", mod_index.name);
            continue;
        }

        // We have to resolve any conflicts inside mod itself
        mod_index.resolve_conflicts(mod_index, ignoreConflict);

        // We try to resolve conflicts with other mods
        for (auto& old : mod_queue) {
            old.resolve_conflicts(mod_index, ignoreConflict);
        }
        mod_queue.push_back(std::move(mod_index));
    }

    auto overlay_index = wad::Index{};
    logi("Merging mods");
    for (auto& mod_index : mod_queue) {
        overlay_index.add_overlay_mod(game_index, mod_index);
        std::erase_if(overlay_index.mounts, [&](auto const& entry) {
            auto const& [mount_name, mounted] = entry;
            return mounted.relpath.generic_string().find("/Maps/") != std::string::npos
                && !mod_index.mounts.contains(mount_name);
        });
    }

    auto const rose_destinations = apply_rose_sounds(overlay_index, game_index, rose_list);
    restore_base_event_banks(overlay_index, game_index, mod_queue, rose_destinations);

    logi("Writing wads");
    fs::create_directories(dst);
    overlay_index.write_to_directory(dst);

    logi("Cleaning up stray wads");
    overlay_index.cleanup_in_directory(dst);

    // Record which game build this overlay was built from. The injector refuses
    // to serve an overlay whose stamp does not match the installed game, which
    // is what prevents a post-patch launch from mounting stale WADs.
    auto const build_id = patcher::game_build_id(game);
    if (!build_id.empty()) {
        logi("Stamping overlay with game build {}", build_id);
        patcher::write_build_stamp(dst, build_id);
    } else {
        logw("Could not identify game build; overlay will not be staleness-checked");
    }
}

static auto mod_runoverlay(fs::path overlay, fs::path config_file, fs::path game, fs::names opts) -> void {
    lol_trace_func(lol_trace_var("{}", overlay), lol_trace_var("{}", config_file), lol_trace_var("{}", game));
    lol_throw_if(overlay.empty());
    lol_throw_if(config_file.empty());

    auto lock = new std::atomic_bool(false);
    auto thread = std::thread([lock] {
        setbuf(stdin, nullptr);
        for (;;) {
            int c = fgetc(stdin);
            if (c != '\n' && c != -1) continue;
            patcher::patch_log("runoverlay: shutdown requested (%s), patch_in_flight=%s",
                               c == -1 ? "stdin EOF" : "newline",
                               *lock ? "YES - waiting" : "no");
            // Abort requested (newline), or the parent dropped the pipe (EOF).
            // Either way, never tear down while a patch is in flight: the game
            // is suspended for that window, and a suspend count is not released
            // when the holder exits, so leaving now would freeze the game for
            // good. Wait for the patch to land.
            while (*lock) {
                std::this_thread::sleep_for(std::chrono::milliseconds(10));
            }
            patcher::patch_log("runoverlay: exiting now");
            fflush(stdout);
            exit(0);
        }
    });
    thread.detach();

    fmtlog::setLogFile(stdout, false);
    auto const opts_str = opts.generic_string();
    patcher::patch_log("runoverlay: START overlay=%s game=%s opts=%s",
                       overlay.c_str(),
                       game.c_str(),
                       opts_str.c_str());
    auto old_msg = patcher::M_DONE;
    try {
        patcher::run(
            [lock, &old_msg](auto msg, char const* arg) {
                if (msg != old_msg) {
                    old_msg = msg;
                    fprintf(stdout, "Status: %s\n", patcher::STATUS_MSG[msg]);
                    fflush(stdout);
                    if (msg == patcher::M_PATCH || msg == patcher::M_NEED_SAVE) {
                        *lock = true;
                        if (arg && *arg) {
                            fprintf(stdout, "Config: %s\n", arg);
                            fflush(stdout);
                        }
                    } else if (*lock) {
                        *lock = false;
                    }
                }
                if (msg == patcher::M_WAIT_EXIT) {
                    if (arg && *arg) {
                        fprintf(stdout, "[DLL] %s\n", arg);
                        fflush(stdout);
                    }
                }
            },
            overlay,
            config_file,
            game,
            opts);
    } catch (patcher::PatcherAborted const&) {
        // nothing to see here, lol
        lol::error::stack().clear();
        return;
    } catch (patcher::PatcherStaleOverlay const&) {
        // The "Status: Overlay is stale" line has already been emitted by the
        // update callback. Exit cleanly so the UI shows a real reason instead of
        // "Patcher exited unexpectedly".
        lol::error::stack().clear();
        return;
    } catch (...) {
        throw;
    }
}

static auto help(fs::path cmd) -> void {
    lol_trace_func(
        "addwad <src> <dst> --game:<path> --noTFT --removeUNK",
        "copy <src> <dst> --game:<path> --noTFT",
        "export <src> <dst> --game:<path> --noTFT",
        "import <src> <dst> --game:<path> --noTFT",
        "mkoverlay <modsdir> <overlay> --game:<path> --mods:<name1>/<name2>/<name3>... --noTFT --ignoreConflict",
        "runoverlay <overlay> <configfile> --game:<path> --opts:<none/configless>...",
        "help");
    lol_throw_msg("Bad command: {}", cmd);
}

int main(int argc, char** argv) {
    // Don't let a broken stdout pipe (parent reader thread exited, etc.) kill us
    // with SIGPIPE — make writes return EPIPE instead. Without this, fprintf to
    // a closed pipe terminates the process by signal, surfacing in Tauri as
    // "Patcher exited unexpectedly (code -1)". Use sigaction (not std::signal)
    // because std::signal's behavior is unspecified on macOS w.r.t. threads.
    {
        struct sigaction sa = {};
        sa.sa_handler = SIG_IGN;
        sigemptyset(&sa.sa_mask);
        sa.sa_flags = 0;
        sigaction(SIGPIPE, &sa, nullptr);
    }

    // Patching freezes the game with task_suspend. A suspend count is not
    // released when the holder dies, so being terminated mid-patch would leave
    // the game frozen for good — thaw it before going away.
    {
        struct sigaction sa = {};
        sa.sa_handler = [](int sig) {
            patcher::emergency_resume();
            _exit(128 + sig);
        };
        sigemptyset(&sa.sa_mask);
        sa.sa_flags = 0;
        sigaction(SIGTERM, &sa, nullptr);
        sigaction(SIGINT, &sa, nullptr);
        sigaction(SIGHUP, &sa, nullptr);
    }

    utility::set_binary_io();
    fmtlog::setHeaderPattern("[{l}] ");
    fmtlog::setLogFile(stdout, false);
    lol::init_logging_thread();
    try {
        fs::path exe, cmd, src, dst;
        auto flags = utility::argv_parse(utility::argv_fix(argc, argv), exe, cmd, src, dst);
        if (cmd == "addwad") {
            mod_addwad(src, dst, flags["--game:"], flags.contains("--noTFT"), flags.contains("--removeUNK"));
        } else if (cmd == "copy") {
            mod_copy(src, dst, flags["--game:"], flags.contains("--noTFT"));
        } else if (cmd == "export") {
            mod_export(src, dst, flags["--game:"], flags.contains("--noTFT"));
        } else if (cmd == "import") {
            mod_import(src, dst, flags["--game:"], flags.contains("--noTFT"));
        } else if (cmd == "mkoverlay") {
            mod_mkoverlay(src,
                          dst,
                          flags["--game:"],
                          flags["--mods:"],
                          flags.contains("--noTFT"),
                          flags.contains("--ignoreConflict"),
                          flags["--rose:"]);
        } else if (cmd == "runoverlay") {
            mod_runoverlay(src, dst, flags["--game:"], flags["--opts:"]);
        } else {
            help(cmd);
        }
        logi("Done!");
    } catch (std::exception const& error) {
        fmtlog::poll(true);
        fflush(stdout);

        fmt::print(stderr, "backtrace: {}\nerror: {}\n", lol::error::stack_trace(), error);
        fflush(stderr);
        return EXIT_FAILURE;
    }

    fmtlog::poll(true);
    fflush(stdout);
    return EXIT_SUCCESS;
}
