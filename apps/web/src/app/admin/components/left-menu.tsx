import MenuItem from './menu-item';
import { UserCircle } from 'lucide-react';
import { useAuth } from '@/auth/AuthContext';
import { UserRoleEnum } from '@/domains/user';

export default function LeftMenu() {
  const { userInfo } = useAuth();
  const isAdministrator = (userInfo?.roles ?? []).includes(UserRoleEnum.Administrator);

  const userName = userInfo?.name || userInfo?.username || 'Admin User';
  const userEmail = userInfo?.email || 'admin@example.com';
  const userAvatar = userInfo?.picture;

  return (
    <aside className="bg-base-200 min-h-full w-64 p-4 flex flex-col border-r border-base-300">
      {/* User Profile Card */}
      <div className="card bg-base-100 shadow-md mb-4">
        <div className="card-body p-4">
          <div className="flex items-center gap-3">
            <div className="avatar">
              <div className="w-12 rounded-full">
                {userAvatar ? (
                  <img src={userAvatar} alt={userName} />
                ) : (
                  <div className="bg-neutral text-neutral-content w-full h-full flex items-center justify-center">
                    <UserCircle className="w-8 h-8" />
                  </div>
                )}
              </div>
            </div>
            <div className="flex-1 min-w-0">
              <h2 className="font-bold text-sm truncate">{userName}</h2>
              <p className="text-xs opacity-70 truncate">{userEmail}</p>
            </div>
          </div>
        </div>
      </div>

      {/* Navigation Menu */}
      <ul className="menu bg-base-200 rounded-box flex-1 w-full">
        <li>
          <MenuItem displayName="Dashboard" slug="/admin" />
        </li>
        <li>
          <details open>
            <summary className="font-semibold">Resources</summary>
            <ul>
              <li>
                <MenuItem displayName="Categories" slug="/admin/categories" />
              </li>
              <li>
                <MenuItem displayName="Blogs" slug="/admin/blogs" />
              </li>
              <li>
                <MenuItem displayName="Media" slug="/admin/media" />
              </li>
            </ul>
          </details>
        </li>
        <li>
          <details open>
            <summary className="font-semibold">Administration</summary>
            <ul>
              <li>
                <MenuItem displayName="Users" slug="/admin/users" />
              </li>
              {isAdministrator && <li><MenuItem displayName="SEO head assets" slug="/admin/seo/head-assets" /></li>}
              {isAdministrator && <li><MenuItem displayName="AI settings" slug="/admin/ai-settings" /></li>}
              {isAdministrator && <li><MenuItem displayName="Backup" slug="/admin/backup" /></li>}
              <li><MenuItem displayName="Authorization" slug="/admin/authorization" /></li>
              <li>
                <MenuItem displayName="MCP connect" slug="/admin/mcp" />
              </li>
            </ul>
          </details>
        </li>
      </ul>
    </aside>
  );
}
