#ifndef AGENT_MANAGE_CORE_H
#define AGENT_MANAGE_CORE_H

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Returns the static UTF-8 version string of agent_manage_core.
 * Do NOT free this pointer.
 */
const char* am_version(void);

/**
 * Dispatches a UTF-8 JSON command request:
 *   { "action": "<action_name>", "payload": { ... }, "data_dir": "<optional>" }
 * Returns a heap-allocated UTF-8 JSON response string:
 *   { "ok": true, "data": ... }
 *   or
 *   { "ok": false, "error": { "code": "...", "message": "...", "details": ... } }
 * Caller MUST free the returned string using am_free_string().
 */
char* am_dispatch(const char* request_json);

/**
 * Frees a string returned by am_dispatch(). Safe to pass NULL.
 */
void am_free_string(char* ptr);

/**
 * Appends a diagnostic message to <data_dir>/logs/error_YYYY-MM-DD.txt when
 * setting.yml has debug: true. No-op when debug is false.
 */
void am_log_debug(const char* level, const char* category, const char* message);

/**
 * Gracefully drains embedded RAG workers/daemons and removes rag_runtime.json.
 * Call right before process exit.
 */
void am_shutdown(void);

#ifdef __cplusplus
}
#endif

#endif /* AGENT_MANAGE_CORE_H */
