import { Navigate, useParams } from 'react-router-dom';

/** Old bookmark: the edit form lives in the users list drawer. */
export default function AdminEditUserPage() {
  const { id } = useParams<{ id: string }>();
  return <Navigate to={`/admin/users?user=${encodeURIComponent(id ?? '')}`} replace />;
}
