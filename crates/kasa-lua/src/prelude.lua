-- kasa.* 의 얇은 래퍼. 모두 kasa.call(소켓 메서드) 이나 kasa.cli(kasaterm-cli) 한 번이다.
-- 이름은 공개 계약이다 — 바꾸면 옛 이름을 별칭으로 한동안 남긴다(docs/lua.md).
-- 실패는 오류를 던지지 않고 nil, "이유" 를 돌려준다(kasa.call 과 같다).

local kasa = kasa
local call, cli = kasa.call, kasa.cli

local _load = load
load = function(chunk, name, _, env)
  return _load(chunk, name, "t", env)
end

-- 시간 상한과 kasa.stop 은 잡혀도 다시 던진다 — pcall 고리가 상한을 피해 가지 못하게.
local fatal = __kasa_fatal
__kasa_fatal = nil
local function rethrow(ok, ...)
  if not ok and fatal() then error((...), 0) end
  return ok, ...
end
local _pcall, _xpcall, _resume = pcall, xpcall, coroutine.resume
pcall = function(...) return rethrow(_pcall(...)) end
xpcall = function(...) return rethrow(_xpcall(...)) end
coroutine.resume = function(...) return rethrow(_resume(...)) end

local function need(value, what)
  if value == nil or value == "" then
    error(what .. " 가 필요하다", 3)
  end
  return value
end

local function field(result, err, key)
  if result == nil then return nil, err end
  return result[key], result
end

kasa.pane = {}
kasa.room = {}

function kasa.pane.list()
  return field(call("surface.list", {}), nil, "surfaces")
end

-- 돌려주는 첫 값은 새 칸 id("%7"), 둘째는 메서드 답 전체다.
function kasa.pane.split(opts)
  opts = opts or {}
  local r, e = call("surface.split", { from = opts.pane, direction = opts.direction or "right", focus = opts.focus == true })
  if r == nil then return nil, e end
  return r.surface and r.surface.id, r
end

function kasa.pane.send(pane, text)
  return call("surface.send_text", { surface_id = need(pane, "pane"), text = need(text, "text") })
end

function kasa.pane.key(pane, key)
  return call("surface.send_key", { surface_id = need(pane, "pane"), key = need(key, "key") })
end

-- 칸 셸의 문법(zsh·fish·PowerShell)으로 명령 줄을 지어 친다.
function kasa.pane.launch(pane, command, opts)
  opts = opts or {}
  return call("surface.launch", { surface_id = need(pane, "pane"), command = need(command, "command"), cwd = opts.cwd })
end

function kasa.pane.peek(pane, lines)
  return field(call("surface.peek", { surface_id = need(pane, "pane"), lines = lines or 30 }), nil, "text")
end

function kasa.pane.capture(pane, path)
  return call("surface.capture", { surface_id = need(pane, "pane"), path = path })
end

function kasa.pane.focus(pane)
  return call("surface.focus", { surface_id = need(pane, "pane") })
end

function kasa.pane.rename(pane, title)
  return call("surface.rename", { surface_id = need(pane, "pane"), title = need(title, "title") })
end

function kasa.pane.close(pane)
  return call("surface.close", { surface_id = need(pane, "pane") })
end

function kasa.room.list()
  return field(call("window.list", {}), nil, "windows")
end

-- 기기를 주면(또는 kasa.machine) 그 기기 자신에 새 방을 만든다 — kasaterm-cli window-new --on 과 같다.
function kasa.room.new(opts)
  opts = opts or {}
  local machine = opts.machine or kasa.machine
  if machine then
    local args = { "window-new", "--on", machine }
    if opts.cwd then table.insert(args, "--cwd") table.insert(args, opts.cwd) end
    return cli(args)
  end
  return call("window.new", {})
end

-- 1 부터 센다(⌘1 이 첫 방).
function kasa.room.switch(n)
  return call("window.switch", { idx = need(n, "n") - 1 })
end

function kasa.room.rename(pane, title)
  return call("window.rename", { surface_id = need(pane, "pane"), title = need(title, "title") })
end

-- kasaterm-cli summon 그대로. opts: brief(필수), beside, new_room, name, cwd, tab, machine.
function kasa.summon(opts)
  opts = opts or {}
  local args = { "summon" }
  local machine = opts.machine or kasa.machine
  if machine then table.insert(args, "--machine") table.insert(args, machine) end
  for _, k in ipairs({ "beside", "new_room", "name", "cwd" }) do
    if opts[k] then
      table.insert(args, "--" .. k:gsub("_", "-"))
      table.insert(args, tostring(opts[k]))
    end
  end
  if opts.tab then table.insert(args, "--tab") end
  table.insert(args, need(opts.brief, "brief"))
  return cli(args)
end

-- 받는 이: "%3", "%3@nachoneko", "이름@기기". kasaterm-cli tell 과 같은 영수증을 돌려준다.
function kasa.tell(to, text)
  return cli("tell", need(to, "to"), need(text, "text"))
end
