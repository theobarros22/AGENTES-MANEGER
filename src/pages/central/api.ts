import { request } from '../../utils/request';

export interface GithubView {
    connected: boolean;
    login?: string | null;
    name?: string | null;
    avatar_url?: string | null;
    scopes: string[];
    source?: 'device_flow' | 'gh_cli' | 'token' | null;
    connected_at?: number | null;
    client_id?: string | null;
    device_scopes: string;
}

export interface ProjectView {
    id: string;
    name: string;
    path: string;
    github_repo?: string | null;
    added_at: number;
    exists: boolean;
    is_git: boolean;
    branch?: string | null;
    head?: string | null;
    last_commit?: string | null;
    last_commit_at?: number | null;
    changed_files?: number | null;
    remote?: string | null;
}

export interface Usage {
    prompt_tokens: number;
    completion_tokens: number;
    total_tokens: number;
}

export interface ChatMessage {
    role: 'user' | 'assistant' | 'error';
    content: string;
    at: number;
    model?: string;
    usage?: Usage;
    duration_ms?: number;
}

export interface Conversation {
    id: string;
    title: string;
    project_id?: string | null;
    model: string;
    created_at: number;
    updated_at: number;
    messages: ChatMessage[];
}

export interface ConversationSummary {
    id: string;
    title: string;
    project_id?: string | null;
    model: string;
    updated_at: number;
    message_count: number;
    total_tokens: number;
    last_message?: string | null;
}

export interface Overview {
    github: GithubView;
    projects: ProjectView[];
    conversations: ConversationSummary[];
    gateway_running: boolean;
}

export interface Repo {
    full_name: string;
    private: boolean;
    description?: string | null;
    default_branch?: string | null;
    updated_at?: string | null;
    html_url?: string | null;
}

export interface ScanHit {
    name: string;
    path: string;
    remote?: string | null;
}

/** Chamada única da Central (comando Tauri `central_command` ou `POST /api/central`). */
export function central<T>(action: string, fields: Record<string, unknown> = {}): Promise<T> {
    return request<T>('central_command', { payload: { action, ...fields } });
}

export function errorText(e: unknown): string {
    if (typeof e === 'string') return e;
    if (e instanceof Error) return e.message;
    return String(e);
}

export function formatTokens(n: number): string {
    if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
    if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
    return `${n}`;
}

export function timeAgo(ms: number): string {
    const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
    if (s < 60) return 'agora';
    if (s < 3600) return `${Math.round(s / 60)} min`;
    if (s < 86400) return `${Math.round(s / 3600)} h`;
    return `${Math.round(s / 86400)} d`;
}

export async function openExternal(url: string) {
    try {
        const { openUrl } = await import('@tauri-apps/plugin-opener');
        await openUrl(url);
    } catch {
        window.open(url, '_blank', 'noopener,noreferrer');
    }
}

export interface Drive {
    path: string;
    label: string;
}

export interface DirEntry {
    name: string;
    path: string;
    is_git: boolean;
}
