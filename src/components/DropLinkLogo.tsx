import React from "react";

interface DropLinkLogoProps {
  className?: string;
}

export const DropLinkLogo: React.FC<DropLinkLogoProps> = ({ className = "h-8 w-8" }) => {
  return (
    <img
      src="/amroldrop-icon.png"
      alt=""
      aria-hidden="true"
      className={`${className} rounded-xl object-contain`}
    />
  );
};
