import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { MessageCircleQuestion, Send } from 'lucide-react';
import { short, type Question } from './shared';

/** ask_user card: an agent stopped and needs a decision. Options become buttons; free text always works. */
export function QuestionCard({ question, busy, onAnswer, showTask }: {
  question: Question;
  busy: boolean;
  onAnswer: (q: Question, answer: string) => void;
  showTask?: boolean;
}) {
  const { t } = useTranslation();
  const [text, setText] = useState('');
  return (
    <div className="rounded-xl border border-amber-300 bg-amber-50 dark:bg-amber-900/20 p-3 space-y-2">
      <div className="flex items-start gap-2">
        <MessageCircleQuestion className="w-4 h-4 mt-0.5 text-amber-600 shrink-0" />
        <div className="min-w-0 flex-1">
          <div className="text-xs text-gray-500">
            {t('orchestration.questions.asked_by', { who: question.askedBy })}
            {question.sha ? ` · SHA ${short(question.sha)}` : ''}
            {showTask && question.taskTitle ? ` · ${question.taskTitle}` : ''}
          </div>
          <div className="text-sm font-medium whitespace-pre-wrap">{question.question}</div>
        </div>
      </div>
      {question.answer ? (
        <div className="text-xs text-gray-500">
          {t('orchestration.questions.answered', { answer: question.answer, who: question.answeredBy || '' })}
        </div>
      ) : (
        <>
          {question.options.length > 0 && (
            <div className="flex flex-wrap gap-2">
              {question.options.map(o => (
                <button key={o} disabled={busy} onClick={() => onAnswer(question, o)} className="btn btn-sm rounded-full bg-white dark:bg-base-200 border border-gray-300 dark:border-base-300 hover:bg-gray-50">
                  {o}
                </button>
              ))}
            </div>
          )}
          <form
            className="flex gap-2"
            onSubmit={e => {
              e.preventDefault();
              if (text.trim()) onAnswer(question, text.trim());
            }}
          >
            <input
              className="input input-bordered input-sm border border-gray-200 dark:border-base-300 rounded-lg flex-1"
              placeholder={t('orchestration.questions.placeholder')}
              value={text}
              onChange={e => setText(e.target.value)}
            />
            <button type="submit" disabled={busy || !text.trim()} className="btn btn-sm rounded-full bg-blue-500 hover:bg-blue-600 text-white border-none">
              <Send className="w-4 h-4" /> {t('orchestration.questions.send')}
            </button>
          </form>
        </>
      )}
    </div>
  );
}

/** Every open card of the page, above the tabs, so a waiting agent is never missed. */
export function PendingQuestions({ questions, busy, onAnswer }: {
  questions: Question[];
  busy: boolean;
  onAnswer: (q: Question, answer: string) => void;
}) {
  const { t } = useTranslation();
  if (questions.length === 0) return null;
  return (
    <div className="space-y-2">
      <div className="text-sm font-semibold">{t('orchestration.questions.title', { count: questions.length })}</div>
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-2">
        {questions.map(q => <QuestionCard key={q.id} question={q} busy={busy} onAnswer={onAnswer} showTask />)}
      </div>
    </div>
  );
}
