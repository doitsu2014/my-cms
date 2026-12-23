import type { ComponentType, KeyboardEvent, MouseEvent, ReactNode } from 'react';
import { useRef } from 'react';
import {
  Bold, ChartNetwork, Code, Eye, Film, Heading1, Heading2, Heading3, Highlighter, Image, Italic, Link, List, ListChecks, ListOrdered,
  Maximize2, Minimize2, Minus, SquareCode, Strikethrough, Subscript, Superscript, Table, TextAlignCenter, TextQuote, Underline,
} from 'lucide-react';
import type { MarkdownCommandName } from './markdown-commands';

type Icon = ComponentType<{ size?: number; 'aria-hidden'?: boolean }>;

const GROUPS: [MarkdownCommandName, Icon][][] = [
  [['Heading 1', Heading1], ['Heading 2', Heading2], ['Heading 3', Heading3]],
  [
    ['Bold', Bold], ['Italic', Italic], ['Strikethrough', Strikethrough], ['Underline', Underline], ['Highlight', Highlighter],
    ['Superscript', Superscript], ['Subscript', Subscript], ['Inline code', Code],
  ],
  [['Bullet list', List], ['Numbered list', ListOrdered], ['Task list', ListChecks], ['Blockquote', TextQuote]],
];
const BLOCKS: [MarkdownCommandName, Icon][] = [
  ['Table', Table], ['Code block', SquareCode], ['Mermaid diagram', ChartNetwork], ['Horizontal rule', Minus],
];

interface ToolbarButtonProps {
  name: string;
  icon: Icon;
  isPressed?: boolean;
  onClick: () => void;
}

/** Keeps the focus and the selection of the editor while the mouse is used on the toolbar. */
const keepEditorFocus = (event: MouseEvent) => event.preventDefault();

function ToolbarButton({ name, icon: ButtonIcon, isPressed, onClick }: ToolbarButtonProps) {
  return (
    <button
      type="button"
      className="btn btn-ghost btn-sm btn-square"
      aria-label={name}
      aria-pressed={isPressed}
      title={name}
      onMouseDown={keepEditorFocus}
      onClick={onClick}
    >
      <ButtonIcon size={16} aria-hidden />
    </button>
  );
}

const Divider = () => <span className="mx-1 w-px self-stretch bg-base-300" aria-hidden="true" />;

interface ToolbarMenuProps {
  name: string;
  label: ReactNode;
  commands: MarkdownCommandName[];
  onCommand: (name: MarkdownCommandName) => void;
}

function ToolbarMenu({ name, label, commands, onCommand }: ToolbarMenuProps) {
  const ref = useRef<HTMLDetailsElement>(null);
  const close = () => {
    if (ref.current) ref.current.open = false;
  };
  return (
    <details
      ref={ref}
      className="dropdown"
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) close();
      }}
      onKeyDown={(event) => {
        if (event.key !== 'Escape' || !ref.current?.open) return;
        event.stopPropagation();
        close();
        ref.current.querySelector('summary')?.focus();
      }}
    >
      <summary className="btn btn-ghost btn-sm px-2" aria-label={name} title={name}>{label}</summary>
      <ul className="dropdown-content menu z-10 w-40 rounded-box border border-base-300 bg-base-100 p-2 shadow">
        {commands.map((command) => (
          <li key={command}>
            <button
              type="button"
              onClick={() => {
                close();
                onCommand(command);
              }}
            >
              {command}
            </button>
          </li>
        ))}
      </ul>
    </details>
  );
}

export interface ToolbarProps {
  /** The id of the editor that the toolbar belongs to. */
  controls: string;
  isFullscreen: boolean;
  onCommand: (name: MarkdownCommandName) => void;
  onImage: () => void;
  onVideo: () => void;
  onPreview: () => void;
  onToggleFullscreen: () => void;
}

/** Arrow keys move between the buttons, next to the usual `Tab`. */
const moveFocus = (event: KeyboardEvent<HTMLDivElement>) => {
  const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
  if (!step) return;
  const buttons = Array.from(event.currentTarget.querySelectorAll<HTMLElement>(':scope > button, :scope > details > summary'));
  const current = buttons.findIndex((button) => button === event.target);
  if (current === -1) return;
  event.preventDefault();
  buttons[(current + step + buttons.length) % buttons.length].focus();
};

export function Toolbar({ controls, isFullscreen, onCommand, onImage, onVideo, onPreview, onToggleFullscreen }: ToolbarProps) {
  const commandButtons = (commands: [MarkdownCommandName, Icon][]) =>
    commands.map(([name, icon]) => <ToolbarButton key={name} name={name} icon={icon} onClick={() => onCommand(name)} />);

  const [headings, inline, lists] = GROUPS;
  return (
    <div
      role="toolbar"
      aria-label="Markdown formatting"
      aria-controls={controls}
      className="flex flex-wrap items-center gap-0.5 rounded-t-lg border-b border-base-300 bg-base-200 p-1.5"
      onKeyDown={moveFocus}
    >
      {commandButtons(headings)}
      <ToolbarMenu name="More headings" label="H4-6" commands={['Heading 4', 'Heading 5', 'Heading 6']} onCommand={onCommand} />
      <Divider />
      {commandButtons(inline)}
      <Divider />
      {commandButtons(lists)}
      <ToolbarMenu name="Align" label={<TextAlignCenter size={16} aria-hidden />} commands={['Align centre', 'Align right', 'Justify']} onCommand={onCommand} />
      <Divider />
      {commandButtons([['Link', Link]])}
      <ToolbarButton name="Image" icon={Image} onClick={onImage} />
      <ToolbarButton name="YouTube video" icon={Film} onClick={onVideo} />
      {commandButtons(BLOCKS)}
      <span className="flex-1" />
      <ToolbarButton name="Preview" icon={Eye} onClick={onPreview} />
      <ToolbarButton name="Fullscreen" icon={isFullscreen ? Minimize2 : Maximize2} isPressed={isFullscreen} onClick={onToggleFullscreen} />
    </div>
  );
}
