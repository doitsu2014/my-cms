import { Home } from 'lucide-react';
import Breadcrumbs from '@/app/admin/components/my-breadcrumbs';
import AiSettingsForm from './ai-settings-form';

export default function AdminAiSettingsPage() {
  return (
    <div className="space-y-6">
      <Breadcrumbs
        items={[
          { label: 'Admin', href: '/admin', icon: <Home className="w-4 h-4" /> },
          { label: 'AI settings' },
        ]}
      />
      <div>
        <h1 className="text-2xl font-bold">AI settings</h1>
        <p className="text-base-content/60 text-sm mt-1">
          Configure the provider, endpoint and model used for editor AI suggestions.
        </p>
      </div>
      <AiSettingsForm />
    </div>
  );
}
