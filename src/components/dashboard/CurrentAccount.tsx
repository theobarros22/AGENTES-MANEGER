import { useState, useMemo } from 'react';
import {
    Mail,
    Tag,
    Laptop,
    Code2,
    Terminal,
    Blocks,
    ArrowRight,
    HelpCircle
} from 'lucide-react';
import { Account, getAccountTier, ActiveClientsStatus } from '../../types/account';
import { useTranslation } from 'react-i18next';
import { getGroupQuotaSummaries, GroupQuotaSummary } from '../../utils/quotaDisplay';
import { GroupQuotaCard } from '../accounts/GroupQuotaCard';
import { getLiveLimitForModel } from '../../utils/liveLimit';
import { parseTags } from '../../utils/tagUtils';
import { isArgonModel } from '../../utils/modelCategory';
import {
    ClientTarget,
    getClientAccountId as resolveClientAccountId,
    resolveActiveClientAccount,
    resolveInitialClientTarget,
} from '../../utils/dashboardGreeting';

interface CurrentAccountProps {
    account?: Account | null;
    accounts?: Account[];
    activeClients?: ActiveClientsStatus;
    quotaView?: string;
    selectedClient?: ClientTarget;
    onSelectClient?: (client: ClientTarget) => void;
    onSwitch?: (targetIde?: string) => void;
}

type ClientTab = ClientTarget;

function CurrentAccount({
    account,
    accounts = [],
    activeClients,
    selectedClient,
    onSelectClient,
    onSwitch
}: CurrentAccountProps) {
    const { t } = useTranslation();

    const [internalTab, setInternalTab] = useState<ClientTab>(() =>
        resolveInitialClientTarget(activeClients)
    );
    const activeTab = selectedClient ?? internalTab;
    const handleSelectTab = (tab: ClientTab) => {
        if (onSelectClient) {
            onSelectClient(tab);
        } else {
            setInternalTab(tab);
        }
    };

    const getClientAccountId = (tab: ClientTab) => resolveClientAccountId(tab, activeClients);

    const clientTabs = [
        {
            key: 'classic' as ClientTab,
            label: t('accounts.client_classic', '经典款'),
            icon: Laptop,
            tooltip: t('accounts.client_classic_tooltip', '当前 Antigravity 经典款客户端登录账号'),
            activeBg: 'bg-white text-night-950 shadow-[0_1px_2px_rgba(0,0,0,0.05)] dark:bg-night-800 dark:text-night-50 dark:shadow-[inset_0_1px_0_rgba(255,255,255,0.06)]',
            activeDot: 'bg-blue-400',
        },
        {
            key: 'ide' as ClientTab,
            label: t('accounts.client_ide', 'IDE'),
            icon: Code2,
            tooltip: t('accounts.client_ide_tooltip', '当前 Antigravity IDE 客户端登录账号'),
            activeBg: 'bg-white text-night-950 shadow-[0_1px_2px_rgba(0,0,0,0.05)] dark:bg-night-800 dark:text-night-50 dark:shadow-[inset_0_1px_0_rgba(255,255,255,0.06)]',
            activeDot: 'bg-sky-400',
        },
        {
            key: 'agy' as ClientTab,
            label: t('accounts.client_cli', 'CLI'),
            icon: Terminal,
            tooltip: t('accounts.client_cli_tooltip', '当前 Antigravity CLI (agy) 登录账号'),
            activeBg: 'bg-white text-night-950 shadow-[0_1px_2px_rgba(0,0,0,0.05)] dark:bg-night-800 dark:text-night-50 dark:shadow-[inset_0_1px_0_rgba(255,255,255,0.06)]',
            activeDot: 'bg-emerald-400',
        },
        {
            key: 'acp' as ClientTab,
            label: t('accounts.client_acp', 'Plugin'),
            icon: Blocks,
            tooltip: t('accounts.client_acp_tooltip', 'Active account in Antigravity IDE Plugin (ACP)'),
            activeBg: 'bg-white text-night-950 shadow-[0_1px_2px_rgba(0,0,0,0.05)] dark:bg-night-800 dark:text-night-50 dark:shadow-[inset_0_1px_0_rgba(255,255,255,0.06)]',
            activeDot: 'bg-violet-400',
        },
    ];

    const displayedAccount = useMemo(
        () => resolveActiveClientAccount(activeTab, accounts, activeClients, account),
        [activeTab, accounts, activeClients, account]
    );

    const tier = displayedAccount ? getAccountTier(displayedAccount) : 'free';
    const hideClaudeGptQuota = (() => {
        try {
            return localStorage.getItem('accounts_hide_claude_gpt_quota') === 'true';
        } catch {
            return false;
        }
    })();
    const groupSummaries: GroupQuotaSummary[] = displayedAccount
        ? getGroupQuotaSummaries(
              displayedAccount.quota?.quota_groups,
              displayedAccount.quota?.models,
              tier
          ).filter((s) => {
              if (s.key !== 'claude') return true;
              if (hideClaudeGptQuota) return false;
              return s.fiveHour != null || s.weekly != null;
          })
        : [];

    const isGroupProtected = (key: 'gemini' | 'claude' | 'argon') => {
        if (!displayedAccount?.protected_models || displayedAccount.protected_models.length === 0)
            return false;
        if (key === 'argon') {
            return displayedAccount.protected_models.some(isArgonModel);
        }
        if (key === 'gemini') {
            const hasDedicatedArgon = groupSummaries.some((s) => s.key === 'argon');
            return displayedAccount.protected_models.some(
                (m) => m.toLowerCase().includes('gemini') && (!hasDedicatedArgon || !isArgonModel(m))
            );
        }
        return displayedAccount.protected_models.some(
            (m) => m.toLowerCase().includes('claude') || m.toLowerCase().includes('gpt')
        );
    };

    return (
        <div className="bg-white dark:bg-night-900 rounded-2xl p-5 border border-night-950/[0.08] dark:border-white/[0.08] h-full flex flex-col">
            {/* 标题栏与客户端分段 Tab */}
            <div className="flex items-center justify-between mb-3 gap-2 flex-wrap">
                <h2 className="text-[15px] font-medium text-night-950 dark:text-night-50 flex items-center gap-2">
                    
                    {t('dashboard.current_account', '当前账号')}
                </h2>

                {/* 客户端 Tab 药丸切换器 */}
                <div className="h-8 flex items-center gap-0.5 p-0.5 rounded-[10px] border border-night-950/[0.08] dark:border-white/[0.08] bg-night-100/60 dark:bg-night-950">
                    {clientTabs.map((tab) => {
                        const Icon = tab.icon;
                        const isActive = activeTab === tab.key;
                        const hasAccount = !!getClientAccountId(tab.key);
                        return (
                            <button
                                key={tab.key}
                                type="button"
                                aria-pressed={isActive}
                                onClick={() => handleSelectTab(tab.key)}
                                title={tab.tooltip}
                                className={`flex items-center gap-1.5 h-full px-2.5 rounded-lg text-xs transition-colors cursor-pointer ${
                                    isActive
                                        ? tab.activeBg
                                        : 'text-night-600 dark:text-night-400 hover:text-night-950 dark:hover:text-night-100'
                                }`}
                            >
                                <Icon className="w-3.5 h-3.5" aria-hidden="true" />
                                <span>{tab.label}</span>
                                {hasAccount && (
                                    <span
                                        className={`w-1.5 h-1.5 rounded-full ${
                                            'bg-emerald-500 dark:bg-[#4cc38a]'
                                        }`}
                                        aria-hidden="true"
                                    />
                                )}
                            </button>
                        );
                    })}
                </div>
            </div>

            {/* 账号详情或空状态 */}
            {!displayedAccount ? (
                <div className="flex-1 flex flex-col items-center justify-center py-6 text-center">
                    <div className="w-12 h-12 rounded-2xl bg-gray-100 dark:bg-base-200 flex items-center justify-center text-gray-400 mb-2.5">
                        <HelpCircle className="w-6 h-6 text-gray-400/80" />
                    </div>
                    <div className="text-sm font-semibold text-gray-700 dark:text-gray-300">
                        {t('dashboard.no_client_account', '该应用当前暂无登录或绑定的账号')}
                    </div>
                    <div className="text-xs text-gray-400 dark:text-gray-500 mt-1 max-w-[260px]">
                        {clientTabs.find((t) => t.key === activeTab)?.tooltip}
                    </div>
                    {onSwitch && (
                        <button
                            onClick={() => onSwitch(activeTab)}
                            className="mt-4 px-4 py-1.5 text-xs font-semibold text-blue-600 dark:text-blue-400 bg-blue-50 dark:bg-blue-900/20 hover:bg-blue-100 dark:hover:bg-blue-900/30 rounded-lg transition-colors flex items-center gap-1 cursor-pointer"
                        >
                            <span>{t('dashboard.go_switch_account', '前往切换账号')}</span>
                            <ArrowRight className="w-3.5 h-3.5" />
                        </button>
                    )}
                </div>
            ) : (
                <div className="space-y-4 flex-1 flex flex-col justify-between">
                    <div className="flex items-center gap-2 flex-wrap mb-1">
                        <div className="flex items-center gap-2 flex-1 min-w-0">
                            <Mail className="w-4 h-4 text-night-500" strokeWidth={1.5} />
                            <span
                                className="text-sm text-night-950 dark:text-night-100 truncate"
                                title={displayedAccount.email}
                            >
                                {displayedAccount.email}
                            </span>
                        </div>

                        {/* 订阅类型 */}
                        {(() => {
                            if (tier === 'ultra') {
                                return (
                                    <span className="flex items-center h-5 px-1.5 rounded border border-night-950/[0.12] dark:border-white/[0.12] font-mono text-[11px] text-night-600 dark:text-night-400 shrink-0">
                                        ULTRA
                                    </span>
                                );
                            } else if (tier === 'pro') {
                                return (
                                    <span className="flex items-center h-5 px-1.5 rounded border border-night-950/[0.12] dark:border-white/[0.12] font-mono text-[11px] text-night-600 dark:text-night-400 shrink-0">
                                        PRO
                                    </span>
                                );
                            } else if (tier === 'plus') {
                                return (
                                    <span className="flex items-center h-5 px-1.5 rounded border border-night-950/[0.12] dark:border-white/[0.12] font-mono text-[11px] text-night-600 dark:text-night-400 shrink-0">
                                        PLUS
                                    </span>
                                );
                            } else {
                                return (
                                    <span className="flex items-center h-5 px-1.5 rounded border border-night-950/[0.12] dark:border-white/[0.12] font-mono text-[11px] text-night-600 dark:text-night-400 shrink-0">
                                        FREE
                                    </span>
                                );
                            }
                        })()}

                        {/* 多标签平铺渲染 (最多显示 2 个，超出的显示 +N 徽章) */}
                        {(() => {
                            const tags = parseTags(displayedAccount.custom_label);
                            if (tags.length === 0) return null;
                            return (
                                <div className="flex items-center gap-1 flex-wrap shrink-0">
                                    {tags.slice(0, 2).map((tag, idx) => (
                                        <span
                                            key={`${tag}-${idx}`}
                                            className="flex items-center gap-1 px-2 py-0.5 rounded-md bg-orange-100 dark:bg-orange-900/30 text-orange-600 dark:text-orange-400 text-[10px] font-bold shadow-sm border border-orange-200/50 dark:border-orange-800/40"
                                        >
                                            <Tag className="w-2.5 h-2.5" aria-hidden="true" />
                                            {tag}
                                        </span>
                                    ))}
                                    {tags.length > 2 && (
                                        <span
                                            className="px-1.5 py-0.5 rounded-md bg-gray-100 dark:bg-base-200 text-gray-500 dark:text-gray-400 text-[10px] font-bold border border-gray-200 dark:border-base-300"
                                            title={tags.slice(2).join(', ')}
                                        >
                                            +{tags.length - 2}
                                        </span>
                                    )}
                                </div>
                            );
                        })()}
                    </div>

                    {/* 统一分组展示: Gemini、Claude/第三方以及专属 Gemini 4 Argon */}
                    <div className="flex flex-col gap-2 my-auto">
                        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                            {groupSummaries
                                .filter((s) => s.key !== 'argon')
                                .map((summary) => (
                                    <GroupQuotaCard
                                        key={summary.key}
                                        summary={summary}
                                        isProtected={isGroupProtected(summary.key)}
                                        liveLimit={
                                            summary.key === 'gemini'
                                                ? getLiveLimitForModel(displayedAccount, 'gemini-pro')
                                                : getLiveLimitForModel(displayedAccount, 'claude')
                                        }
                                    />
                                ))}
                        </div>
                        {(() => {
                            const argon = groupSummaries.find((s) => s.key === 'argon');
                            if (!argon) return null;
                            return (
                                <div className="w-full">
                                    <GroupQuotaCard
                                        summary={argon}
                                        isProtected={isGroupProtected('argon')}
                                        liveLimit={
                                            getLiveLimitForModel(displayedAccount, 'gemini-4-neon') ||
                                            getLiveLimitForModel(displayedAccount, 'gemini-4-carbon') ||
                                            getLiveLimitForModel(displayedAccount, 'gemini-4-argon') ||
                                            getLiveLimitForModel(displayedAccount, 'gemini-pro-orchestrator')
                                        }
                                        fullWidth
                                    />
                                </div>
                            );
                        })()}
                    </div>

                    {onSwitch && (
                        <div className="pt-2">
                            <button
                                type="button"
                                className="w-full h-9 px-3 text-[13px] text-night-950 dark:text-night-100 bg-night-50 dark:bg-night-800 border border-night-950/[0.08] dark:border-white/[0.08] rounded-lg hover:bg-night-100 dark:hover:bg-[#2c2f31] active:scale-[0.98] transition-[background-color,transform] cursor-pointer"
                                onClick={() => onSwitch(activeTab)}
                            >
                                {t('dashboard.switch_account', '切换账号')}
                            </button>
                        </div>
                    )}
                </div>
            )}
        </div>
    );
}

export default CurrentAccount;

