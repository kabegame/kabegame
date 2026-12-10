-- Kabegame ↔ Noctalia 壁纸桥。
--
-- Kabegame 4.7.1 起在暴露 `zwlr_layer_shell_v1` 的 Wayland 会话里把图片 / 视频 /
-- Wallpaper Engine 壁纸直接画到每个输出的 background 层；Noctalia 的壁纸也在同一层。
-- 两个表面谁盖谁由合成器按创建顺序决定，因此这个服务在 Kabegame 渲染期间：
--
--   1. 把当前壁纸的静态图（图片本身；视频 / WPE 用图库缩略图）交给 Noctalia，
--      让 Material You 调色板跟随 Kabegame 的壁纸；
--   2. 关掉 Noctalia 自己的壁纸表面，避免两个 background 表面抢叠放顺序。
--
-- Kabegame 停止渲染（关闭壁纸、清空、切模式、进程退出）后把表面还给 Noctalia。
--
-- 只在确认 Kabegame 已启用通用 layer-shell 后端（日志行）后接管：4.7.0 及更早
-- 版本在普通 Wayland 桌面上并不渲染背景层，贸然关掉 Noctalia 的壁纸会只剩底色。

noctalia.setUpdateInterval(2000)

local home = noctalia.getenv("HOME") or ""
local data_home = noctalia.getenv("XDG_DATA_HOME") or (home .. "/.local/share")
local kg_dir = data_home .. "/Kabegame"
local settings_path = kg_dir .. "/settings.json"
local db_path = kg_dir .. "/images.db"
local logs_dir = kg_dir .. "/logs"

local managed = {}          -- connector -> true（本服务关掉的 Noctalia 壁纸表面）
local managed_count = 0
local applied_id = nil      -- 已接管的 Kabegame 图片 id
local applied_preview = nil -- 已交给 Noctalia 的静态图
local preview_cache = {}    -- image id -> 静态图路径（false = 这张图没有可用的静态图）
local suppressed_id = nil   -- IPC release 时记住的图片 id；同一张图不再自动接管
local busy = false          -- 本 tick 是否还在等异步回调
local gate_ticks = 0
local layer_shell_ready = false
local sqlite_ready = noctalia.commandExists("sqlite3")
local pgrep_ready = noctalia.commandExists("pgrep")
local warned_no_sqlite = false

local function log(message)
  noctalia.log("[kabegame] " .. tostring(message))
end

local function shell_quote(value)
  return "'" .. tostring(value):gsub("'", "'\\''") .. "'"
end

local function read_settings()
  local raw = noctalia.readFile(settings_path)
  if type(raw) ~= "string" or raw == "" then
    return nil
  end
  local ok, decoded = pcall(noctalia.json.decode, raw)
  if not ok or type(decoded) ~= "table" then
    return nil
  end
  return decoded
end

-- 当前是否由 Kabegame 在背景层渲染壁纸：
-- 壁纸开启、模式为 native（layer-shell 桌面的自渲染模式）、显示器模式为 multiple
-- （layer-shell 后端的唯一选项）、有当前图片。
local function current_image_id(settings)
  if type(settings) ~= "table" then
    return nil
  end
  if settings.wallpaperEnabled ~= true then
    return nil
  end
  if settings.wallpaperMode ~= "native" then
    return nil
  end
  local display_mode = settings.wallpaperDisplayMode
  if type(display_mode) == "string" and display_mode ~= "multiple" then
    return nil
  end
  local targets = settings.wallpaperTargets
  if type(targets) ~= "table" then
    return nil
  end
  local target = targets["multiple"]
  if type(target) ~= "table" then
    return nil
  end
  local id = target.currentImageId
  if id == nil then
    return nil
  end
  local text = tostring(id)
  if text == "" or text == "null" then
    return nil
  end
  return text
end

-- Kabegame 4.7.1 的通用 layer-shell 后端启用时会写这行日志。旧版本没有这行，
-- 不能接管（它们不渲染背景层）。最多读最近 3 个日志，命中后本进程内缓存。
local function layer_shell_backend_active()
  if layer_shell_ready then
    return true
  end
  if gate_ticks > 0 then
    gate_ticks = gate_ticks - 1
    return false
  end
  gate_ticks = 15 -- 约 30 秒复查一次

  local entries = noctalia.listDir(logs_dir)
  if type(entries) ~= "table" then
    return false
  end
  local logs = {}
  for _, name in ipairs(entries) do
    if type(name) == "string"
        and name:sub(1, 9) == "kabegame."
        and name:sub(-4) == ".log" then
      logs[#logs + 1] = name
    end
  end
  if #logs == 0 then
    return false
  end
  table.sort(logs, function(a, b)
    return a > b
  end)

  for index = 1, math.min(3, #logs) do
    local content = noctalia.readFile(logs_dir .. "/" .. logs[index])
    if type(content) == "string"
        and content:find("启用通用 layer-shell 壁纸后端", 1, true) ~= nil then
      layer_shell_ready = true
      log("detected Kabegame's generic layer-shell wallpaper backend")
      return true
    end
  end
  return false
end

-- 查当前图片的静态图：图片用原图；视频 / WPE（视频、网页、场景）用图库缩略图。
local function preview_for(id, callback)
  local cached = preview_cache[id]
  if cached ~= nil then
    callback(cached or nil)
    return
  end

  if not sqlite_ready then
    if not warned_no_sqlite then
      warned_no_sqlite = true
      log("sqlite3 not found; install sqlite so Noctalia can follow the wallpaper palette")
    end
    callback(nil)
    return
  end

  local sql = "SELECT type, local_path, thumbnail_path FROM images WHERE id = "
      .. shell_quote(id) .. " LIMIT 1;"
  local command = "sqlite3 -readonly -json " .. shell_quote(db_path) .. " " .. shell_quote(sql)
  local started = noctalia.runAsync(command, function(result)
    local preview = nil
    local saw_row = false
    if result ~= nil
        and result.exitCode == 0
        and type(result.stdout) == "string"
        and result.stdout ~= "" then
      local ok, rows = pcall(noctalia.json.decode, result.stdout)
      if ok and type(rows) == "table" and #rows > 0 and type(rows[1]) == "table" then
        saw_row = true
        local row = rows[1]
        local media_type = tostring(row.type or "")
        local local_path = tostring(row.local_path or "")
        local thumbnail = tostring(row.thumbnail_path or "")
        if media_type:sub(1, 6) == "image/" and local_path ~= "" then
          preview = local_path
        elseif thumbnail ~= "" then
          preview = thumbnail
        end
      end
    end
    if preview ~= nil and preview ~= "" then
      preview_cache[id] = preview
    elseif saw_row then
      preview_cache[id] = false
    end
    callback(preview)
  end)
  if started ~= true then
    callback(nil)
  end
end

-- 让每个输出都处于交给 Kabegame 的状态。refresh_wallpaper 为 true 时重设静态图
-- （换了壁纸），否则只补新接入的输出。
local function ensure_outputs(preview, refresh_wallpaper)
  local outputs = noctalia.outputs()
  if type(outputs) ~= "table" then
    return false
  end
  local any = false
  for _, output in ipairs(outputs) do
    local name = output and output.name
    if type(name) == "string" and name ~= "" then
      if refresh_wallpaper or managed[name] == nil then
        noctalia.setWallpaper(name, preview)
      end
      if managed[name] == nil then
        noctalia.setWallpaperEnabled(name, false)
        managed[name] = true
        managed_count = managed_count + 1
      end
      any = true
    end
  end
  return any
end

local function release()
  for name in pairs(managed) do
    noctalia.setWallpaperEnabled(name, true)
  end
  managed = {}
  managed_count = 0
  applied_id = nil
  applied_preview = nil
end

local function check_alive(callback)
  if pgrep_ready then
    local started = noctalia.runAsync("pgrep -x kabegame >/dev/null 2>&1", function(result)
      callback(result ~= nil and result.exitCode == 0)
    end)
    if started ~= true then
      callback(false)
    end
    return
  end
  -- pgrep 不在时退回到宿主进程匹配（按命令行子串，可能误报）；再不行看 IPC socket。
  local started = noctalia.processMatches(function(matched)
    callback(matched == true)
  end, "kabegame")
  if started ~= true then
    callback(noctalia.fileExists(socket_path))
  end
end

local function refresh()
  if busy then
    return
  end
  busy = true

  check_alive(function(alive)
    if not alive then
      if applied_id ~= nil or managed_count > 0 then
        release()
        log("Kabegame is not running; restored Noctalia wallpapers")
      end
      busy = false
      return
    end

    if not layer_shell_backend_active() then
      if applied_id ~= nil or managed_count > 0 then
        release()
      end
      busy = false
      return
    end

    local id = current_image_id(read_settings())
    if id == nil then
      suppressed_id = nil
      if applied_id ~= nil or managed_count > 0 then
        release()
        log("Kabegame stopped rendering; restored Noctalia wallpapers")
      end
      busy = false
      return
    end

    -- 用户通过 IPC release 过：同一张图保持交给 Noctalia，换图或 refresh 后恢复接管。
    if suppressed_id ~= nil then
      if suppressed_id == id then
        busy = false
        return
      end
      suppressed_id = nil
    end

    preview_for(id, function(preview)
      if preview == nil
          or preview == ""
          or not noctalia.fileExists(preview) then
        if applied_id ~= nil or managed_count > 0 then
          release()
          log("no usable still for image " .. id .. "; restored Noctalia wallpapers")
        end
        busy = false
        return
      end

      if id ~= applied_id or preview ~= applied_preview then
        if ensure_outputs(preview, true) then
          applied_id = id
          applied_preview = preview
          log("handed outputs to Kabegame (image " .. id .. ", still " .. preview .. ")")
        end
      else
        ensure_outputs(preview, false)
      end
      busy = false
    end)
  end)
end

function update()
  refresh()
end

function onExit(signal, reason)
  release()
end

function onIpc(event, payload)
  if event == "release" then
    suppressed_id = applied_id
    release()
    log("released outputs by IPC request")
  elseif event == "refresh" then
    suppressed_id = nil
    layer_shell_ready = false
    gate_ticks = 0
    preview_cache = {}
    refresh()
  elseif event == "status" then
    log("status: applied=" .. tostring(applied_id)
        .. " still=" .. tostring(applied_preview)
        .. " outputs=" .. tostring(managed_count)
        .. " layer_shell=" .. tostring(layer_shell_ready)
        .. " sqlite=" .. tostring(sqlite_ready))
  end
end

log("service started (data dir: " .. kg_dir .. ")")
refresh()
