import type { LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { cn } from '../../utils/cn';

interface EmptyStateProps {
    icon: LucideIcon;
    title: string;
    description?: string;
    /** Primary call to action (button or link) rendered under the text. */
    action?: ReactNode;
    className?: string;
}

/**
 * Shared empty-state block: icon, short title, optional hint and a call to action.
 * Use it wherever a list can be empty so users always know what to do next.
 */
export function EmptyState({ icon: Icon, title, description, action, className }: EmptyStateProps) {
    return (
        <div
            role="status"
            className={cn(
                'flex flex-col items-center justify-center text-center px-6 py-16 gap-3',
                className,
            )}
        >
            <div className="w-14 h-14 rounded-2xl bg-gray-100 dark:bg-base-200 flex items-center justify-center">
                <Icon className="w-7 h-7 text-gray-400 dark:text-gray-500" aria-hidden="true" />
            </div>
            <div className="space-y-1 max-w-md">
                <p className="text-base font-semibold text-gray-800 dark:text-gray-100">{title}</p>
                {description && (
                    <p className="text-sm text-gray-500 dark:text-gray-400">{description}</p>
                )}
            </div>
            {action && <div className="pt-1">{action}</div>}
        </div>
    );
}

export default EmptyState;
