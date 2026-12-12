/**
 * Ferramentas que a Central reúne. Cada uma vem de uma PR própria; a Central
 * só mostra o atalho quando a página existe neste build (detectado pelos
 * arquivos em src/pages), então nada precisa mudar aqui quando elas forem mescladas.
 */
const pages = import.meta.glob('../*.tsx');

export interface CentralTool {
    id: string;
    route: string;
    file: string;
    pr?: number;
    icon: 'bot' | 'workflow' | 'wand' | 'users' | 'network' | 'activity';
}

export const CENTRAL_TOOLS: CentralTool[] = [
    { id: 'agents', route: '/native-agents', file: '../NativeAgents.tsx', pr: 5, icon: 'bot' },
    { id: 'orchestration', route: '/orchestration', file: '../Orchestration.tsx', pr: 10, icon: 'workflow' },
    { id: 'ui_generator', route: '/ui-generator', file: '../UiGenerator.tsx', pr: 12, icon: 'wand' },
    { id: 'accounts', route: '/accounts', file: '../Accounts.tsx', icon: 'users' },
    { id: 'proxy', route: '/api-proxy', file: '../ApiProxy.tsx', icon: 'network' },
    { id: 'monitor', route: '/monitor', file: '../Monitor.tsx', icon: 'activity' },
];

export function isToolAvailable(tool: CentralTool): boolean {
    return tool.file in pages;
}
