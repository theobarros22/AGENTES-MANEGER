import { Clock, Layers, Lock } from 'lucide-react';
import { Gemini } from '@lobehub/icons';
import { useTranslation } from 'react-i18next';
import { cn } from '../../utils/cn';
import { getQuotaColor, formatTimeRemaining, getTimeRemainingColor } from '../../utils/format';
import type { GroupQuotaSummary } from '../../utils/quotaDisplay';
import type { LiveLimitStatus } from '../../types/account';
import { getLiveLimitState } from '../../utils/liveLimit';

interface GroupQuotaCardProps {
    summary: GroupQuotaSummary;
    liveLimit?: LiveLimitStatus;
    isProtected?: boolean;
    compact?: boolean;
    fullWidth?: boolean;
    /** Rótulo e ícone próprios, para contas fora do pool (Claude Code, Codex). */
    label?: string;
    icon?: React.ComponentType<{ size?: number; className?: string; 'aria-hidden'?: boolean | 'true' }>;
}

export function GroupQuotaCard({ summary, liveLimit, isProtected, fullWidth, label: labelOverride, icon }: GroupQuotaCardProps) {
    const { t } = useTranslation();
    const liveState = getLiveLimitState(liveLimit);
    const isUnavailable = liveState.isActive || summary.isWeeklyExhausted;

    const fiveHour = summary.fiveHour;
    const weekly = summary.weekly;
    const fiveHourPercentage = fiveHour?.percentage ?? 0;
    const weeklyPercentage = weekly?.percentage ?? 0;

    const label = labelOverride ??
        (summary.key === 'gemini'
            ? 'Gemini'
            : summary.key === 'argon'
                ? (fullWidth ? 'Gemini 4 Neon' : 'G4 Neon')
                : 'Claude');
    const isMultiBucket = fiveHour !== undefined && weekly !== undefined;
    // 当上方已有 5H 展示完整 label 时，下方周配额条采用紧凑前缀，彻底避免横向截断
    const weeklyLabel = isMultiBucket
        ? (labelOverride ?? (summary.key === 'gemini' ? 'Gemini' : summary.key === 'claude' ? 'Claude' : label))
        : label;

    const formatTooltip = (windowType: '5h' | 'weekly') => {
        const windowLabel = windowType === '5h' ? '5H' : t('accounts.quota_window_weekly_short', '周配额');
        const titleLine = `${label} (${windowLabel})`;
        const currentPercentage = windowType === '5h' ? fiveHourPercentage : weeklyPercentage;
        const pctLine = t('accounts.remaining_quota', '剩余配额: {{percentage}}%', { percentage: currentPercentage });
        const resetTime = windowType === '5h' ? fiveHour?.resetTime : weekly?.resetTime;
        const timeLine = resetTime
            ? t('accounts.reset_in', '重置: {{time}}', { time: formatTimeRemaining(resetTime) })
            : '';
        const models = summary.supportedModels && summary.supportedModels.length > 0
            ? `\n${t('accounts.supported_official_models', '支持官方模型 ({{count}}个):', { count: summary.supportedModels.length })}\n• ${summary.supportedModels.join('\n• ')}`
            : '';
        return [titleLine, pctLine, timeLine].filter(Boolean).join(' | ') + models;
    };
    // Icons take the text color: the mono Gemini mark, a plain glyph for the Claude & GPT pool.
    const Icon = icon ?? (summary.key === 'gemini' || summary.key === 'argon' ? Gemini : Layers);

    const getBgColorClass = (p: number) => {
        const color = getQuotaColor(p);
        switch (color) {
            case 'success': return 'bg-night-400 dark:bg-night-500';
            case 'warning': return 'bg-amber-500';
            case 'error': return 'bg-rose-500';
            default: return 'bg-night-400';
        }
    };

    const getTextColorClass = (p: number) => {
        const color = getQuotaColor(p);
        switch (color) {
            case 'success': return 'text-night-950 dark:text-night-100';
            case 'warning': return 'text-amber-600 dark:text-amber-400';
            case 'error': return 'text-rose-600 dark:text-rose-400';
            default: return 'text-night-500';
        }
    };

    const getTimeColorClass = (time?: string) => {
        if (!time) return 'text-gray-300 dark:text-gray-600';
        const color = getTimeRemainingColor(time);
        switch (color) {
            case 'warning': return 'text-amber-600 dark:text-amber-400';
            default: return 'text-night-500';
        }
    };

    return (
        <div className="flex flex-col gap-1 min-w-0">
            {/* 5H 滑动配额胶囊条 (仅当 5H 存在时渲染) */}
            {fiveHour !== undefined && (
                <div
                    className={cn(
                        "relative min-h-[26px] py-1 flex items-center px-1.5 rounded-md overflow-hidden border border-night-950/[0.06] dark:border-white/[0.06] bg-night-50/60 dark:bg-white/[0.02] group/quota transition-colors",
                        isUnavailable && "border-rose-400/70 dark:border-rose-500/70 bg-rose-50/80 dark:bg-rose-950/30 ring-rose-400/30"
                    )}
                    title={summary.isWeeklyExhausted ? t('accounts.weekly_exhausted_tooltip') : formatTooltip('5h')}
                >
                    {/* Full-height Soft Progress Fill */}
                    <div className="absolute inset-0 overflow-hidden pointer-events-none">
                        <div
                            className={cn(
                                "h-full transition-[width] duration-500 ease-out opacity-[0.14] dark:opacity-[0.16]",
                                isUnavailable ? "bg-rose-500" : getBgColorClass(fiveHourPercentage)
                            )}
                            style={{ width: `${fiveHourPercentage}%` }}
                        />
                    </div>

                    {/* Content */}
                    <div className="relative z-10 w-full flex items-center text-[11px] font-mono tabular-nums leading-none gap-1.5">
                        {/* Title + Icon */}
                        <span className={cn(
                            "flex-1 min-w-0 font-sans text-night-700 dark:text-night-300 truncate text-left flex items-center gap-1.5",
                            isUnavailable && "text-rose-700 dark:text-rose-300"
                        )}>
                            <Icon size={12} className="shrink-0 text-night-500" aria-hidden="true" />
                            <span className="truncate">{label}</span>
                            <span className="text-[10px] text-night-500 shrink-0">5H</span>
                        </span>

                        {/* Reset Time */}
                        <div className="min-w-[60px] flex justify-start shrink-0">
                            {fiveHour.resetTime ? (
                                <span className={cn("flex items-center gap-0.5 font-medium transition-colors truncate", getTimeColorClass(fiveHour.resetTime))}>
                                    <Clock className="w-2.5 h-2.5 shrink-0" aria-hidden="true" />
                                    {formatTimeRemaining(fiveHour.resetTime)}
                                </span>
                            ) : (
                                <span className="text-night-500">N/A</span>
                            )}
                        </div>

                        {/* Percentage */}
                        <span className={cn(
                            "text-right font-medium tabular-nums transition-colors flex items-center justify-end gap-0.5 shrink-0 min-w-[34px]",
                            isUnavailable ? "text-rose-700 dark:text-rose-300" : getTextColorClass(fiveHourPercentage)
                        )}>
                            {isProtected && (
                                <span title={t('accounts.quota_protected')}><Lock className="w-2.5 h-2.5 text-amber-500" aria-hidden="true" /></span>
                            )}
                            {`${fiveHourPercentage}%`}
                        </span>
                    </div>
                </div>
            )}

            {/* 周配额胶囊条 */}
            {weekly && (
                <div
                    className={cn(
                        "relative min-h-[26px] py-1 flex items-center px-1.5 rounded-md overflow-hidden border border-night-950/[0.06] dark:border-white/[0.06] bg-night-50/60 dark:bg-white/[0.02] group/quota transition-colors",
                        summary.key === 'argon' && !isUnavailable && "border-signal-500/20",
                        summary.isWeeklyExhausted && "border-rose-400/70 dark:border-rose-500/70 bg-rose-50/80 dark:bg-rose-950/30 ring-rose-400/30",
                        fiveHour === undefined && isUnavailable && "border-rose-400/70 dark:border-rose-500/70 bg-rose-50/80 dark:bg-rose-950/30 ring-rose-400/30"
                    )}
                    title={formatTooltip('weekly')}
                >
                    {/* Full-height Soft Progress Fill */}
                    <div className="absolute inset-0 overflow-hidden pointer-events-none">
                        <div
                            className={cn(
                                "h-full transition-[width] duration-500 ease-out opacity-[0.14] dark:opacity-[0.16]",
                                summary.isWeeklyExhausted ? "bg-rose-500" : getBgColorClass(weeklyPercentage)
                            )}
                            style={{ width: `${weeklyPercentage}%` }}
                        />
                    </div>

                    {/* Content */}
                    <div className="relative z-10 w-full flex items-center text-[11px] font-mono tabular-nums leading-none gap-1.5">
                        <span className={cn(
                            "flex-1 min-w-0 font-sans text-night-700 dark:text-night-300 truncate text-left flex items-center gap-1.5",
                            (summary.isWeeklyExhausted || (fiveHour === undefined && isUnavailable)) && "text-rose-700 dark:text-rose-300"
                        )}>
                            {/* 统一展示图标、分组名称与周配额标识 */}
                            <Icon size={12} className="shrink-0 text-night-500" aria-hidden="true" />
                            <span className="truncate">{weeklyLabel}</span>
                            <span className="text-[10px] text-night-500 shrink-0">
                                {t('accounts.quota_window_weekly_short', '周配额')}
                            </span>
                            {weekly.cycleTokens !== undefined && weekly.cycleTokens !== null && weekly.cycleTokens > 0 && (
                                <span className="text-[10px] font-medium text-gray-600 dark:text-gray-300 shrink-0"
                                      title={t('accounts.weekly_tokens_tooltip')}>
                                    ({weekly.cycleTokens.toLocaleString('en-US', { notation: 'compact', maximumFractionDigits: 1 })})
                                </span>
                            )}
                            {summary.key === 'argon' && (
                                <span className="hidden sm:inline-flex items-center gap-1 shrink-0 ml-0.5">
                                    <span className="keycap !h-4 !text-[9px]">High</span>
                                    <span className="keycap !h-4 !text-[9px]">Med</span>
                                    <span className="keycap !h-4 !text-[9px]">Low</span>
                                </span>
                            )}
                        </span>

                        {/* Weekly Reset Time */}
                        <div className="min-w-[60px] flex justify-start shrink-0">
                            {weekly.resetTime ? (
                                <span className={cn("flex items-center gap-0.5 font-medium transition-colors truncate", getTimeColorClass(weekly.resetTime))}>
                                    <Clock className="w-2.5 h-2.5 shrink-0" aria-hidden="true" />
                                    {formatTimeRemaining(weekly.resetTime)}
                                </span>
                            ) : (
                                <span className="text-night-500">N/A</span>
                            )}
                        </div>

                        {/* Percentage */}
                        <span className={cn(
                            "text-right font-medium tabular-nums transition-colors flex items-center justify-end gap-0.5 shrink-0 min-w-[34px]",
                            summary.isWeeklyExhausted ? "text-rose-700 dark:text-rose-300" : getTextColorClass(weeklyPercentage)
                        )}>
                            {fiveHour === undefined && isProtected && (
                                <span title={t('accounts.quota_protected')}><Lock className="w-2.5 h-2.5 text-amber-500" aria-hidden="true" /></span>
                            )}
                            {weeklyPercentage}%
                        </span>
                    </div>
                </div>
            )}

            {/* 如果两者都不存在（数据缺失），展示占位条 */}
            {fiveHour === undefined && !weekly && (
                <div className="relative min-h-[26px] py-1 flex items-center px-1.5 rounded-md overflow-hidden border border-gray-100/50 dark:border-white/5 bg-gray-50/30 dark:bg-white/5">
                    <div className="relative z-10 w-full flex items-center text-[11px] font-mono tabular-nums leading-none gap-1.5">
                        <span className="flex-1 min-w-0 text-gray-700 dark:text-gray-200 font-bold truncate text-left flex items-center gap-1">
                            <Icon size={12} className="shrink-0 opacity-60" aria-hidden="true" />
                            <span className="truncate">{label}</span>
                        </span>
                        <span className="text-right font-bold text-gray-600 dark:text-gray-400 shrink-0 min-w-[34px]">
                            -
                        </span>
                    </div>
                </div>
            )}
        </div>
    );
}
