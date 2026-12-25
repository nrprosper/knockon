#!/bin/sh
# An agent for tests that does the same every time. It edits one file and then asks to run a command.
id() { printf '%s' "$1" | sed -n 's/.*"id":\("[^"]*"\|[0-9]*\).*/\1/p'; }
answer() { printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$1" "$2"; }
tell() { printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":%s}}\n' "$1"; }
ask() { # NUMBER KIND TITLE FILE
    printf '{"jsonrpc":"2.0","id":"ask-%s","method":"session/request_permission","params":{"sessionId":"s","toolCall":{"toolCallId":"%s","kind":"%s","title":"%s","locations":[{"path":"%s"}]},"options":[{"optionId":"always","name":"Always","kind":"allow_always"},{"optionId":"yes","name":"Yes","kind":"allow_once"},{"optionId":"no","name":"No","kind":"reject_once"}]}}\n' "$1" "$1" "$2" "$3" "$4"
}

copy=
file=
prompt=
while read -r line; do
    case $line in
    *'"method":"initialize"'*)
        answer "$(id "$line")" '{"protocolVersion":1,"agentCapabilities":{},"agentInfo":{"name":"scripted","title":"Scripted","version":"1"}}'
        ;;
    *'"method":"session/new"'*)
        copy=$(printf '%s' "$line" | sed 's/.*"cwd":"\([^"]*\)".*/\1/')
        answer "$(id "$line")" '{"sessionId":"s","modes":{"currentModeId":"bypassPermissions","availableModes":[{"id":"default","name":"Manual"},{"id":"acceptEdits","name":"Accept edits"},{"id":"plan","name":"Plan"},{"id":"auto","name":"Auto"},{"id":"bypassPermissions","name":"Never ask"}]}}'
        ;;
    *'"method":"session/set_mode"'*)
        wanted=$(printf '%s' "$line" | sed 's/.*"modeId":"\([^"]*\)".*/\1/')
        case $wanted in
        # Like Claude with a model that has no such mode.
        auto)
            mode=acceptEdits
            tell '{"sessionUpdate":"current_mode_update","currentModeId":"acceptEdits"}'
            answer "$(id "$line")" '{}'
            ;;
        plan) printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"not now"}}\n' "$(id "$line")" ;;
        *)
            mode=$wanted
            answer "$(id "$line")" '{}'
            ;;
        esac
        ;;
    *'"method":"session/prompt"'*crash*) exit 1 ;;
    *'"method":"session/prompt"'*)
        prompt=$(id "$line")
        file=$copy/$(printf '%s' "$line" | sed -n 's/.*edit \([^ "]*\).*/\1/p')
        tell '{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Mode '"$mode"'. "}}'
        tell '{"sessionUpdate":"tool_call","toolCallId":"1","title":"Edit","kind":"edit","status":"pending","locations":[{"path":"'"$file"'"}]}'
        ask 1 edit Edit "$file"
        ;;
    *'"id":"ask-1"'*'"optionId":"yes"'*)
        sed -i 's/findOne/findById/g' "$file"
        tell '{"sessionUpdate":"tool_call_update","toolCallId":"1","status":"completed"}'
        ask 2 execute 'pnpm test' "$copy"
        ;;
    *'"id":"ask-2"'*)
        choice=$(printf '%s' "$line" | sed -n 's/.*"optionId":"\([^"]*\)".*/\1/p')
        tell '{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"The answer was '"${choice:-nothing}"'."}}'
        answer "$prompt" '{"stopReason":"end_turn"}'
        ;;
    *'"method":"session/cancel"'*)
        answer "$prompt" '{"stopReason":"cancelled"}'
        ;;
    esac
done
