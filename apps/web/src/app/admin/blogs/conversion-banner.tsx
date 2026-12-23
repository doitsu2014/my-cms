import { useId } from 'react';

export interface ConversionBannerProps {
  /** What the text is, for example "article" or "translation". */
  subject: string;
  losses: string[];
  /** True once the text will be saved as Markdown. */
  isConverting: boolean;
  onCompare: () => void;
  onConvert: () => void;
  onDiscard: () => void;
}

/** Tells the author that a text is still stored as HTML, and what saving it as Markdown loses. */
export function ConversionBanner({ subject, losses, isConverting, onCompare, onConvert, onDiscard }: ConversionBannerProps) {
  const titleId = useId();
  const compare = <button type="button" className="btn btn-sm" onClick={onCompare}>Compare HTML and Markdown</button>;

  if (isConverting) {
    return (
      <section aria-labelledby={titleId} className="mb-3 rounded-box border border-info bg-info/10 p-4 text-sm">
        <h3 id={titleId} className="font-semibold">This {subject} will be saved as Markdown</h3>
        <p className="mt-1">
          The original HTML is kept as a backup. {losses.length === 0 ? 'Nothing will be lost.' : `${losses.length} ${losses.length === 1 ? 'thing' : 'things'} will be lost.`}
        </p>
        <div className="mt-3 flex flex-wrap gap-2">
          {compare}
          <button type="button" className="btn btn-sm" onClick={onDiscard}>Discard my changes and keep HTML</button>
        </div>
      </section>
    );
  }

  return (
    <section aria-labelledby={titleId} className="mb-3 rounded-box border border-warning bg-warning/10 p-4 text-sm">
      <h3 id={titleId} className="font-semibold">This {subject} is still stored as HTML</h3>
      <p className="mt-1">
        Below is a Markdown version of it. Nothing changes until you edit it and save. Saving other fields, such as the title, keeps the HTML.
      </p>
      {losses.length === 0 ? (
        <p className="mt-2">Nothing will be lost if you save it as Markdown.</p>
      ) : (
        <>
          <p className="mt-2 font-semibold">These will be lost if you save it as Markdown:</p>
          <ul className="mt-1 list-disc space-y-0.5 pl-5">
            {losses.map((loss) => <li key={loss}>{loss}</li>)}
          </ul>
        </>
      )}
      <div className="mt-3 flex flex-wrap gap-2">
        {compare}
        <button type="button" className="btn btn-sm" onClick={onConvert}>Convert without editing</button>
      </div>
    </section>
  );
}
